// Lumen for Samsung TV (Tizen). A full app driven by the TV remote (sign in, Home, Live TV,
// Movies, Series, Search, details, player) and a cast target for the phone, like YouTube's TV app:
// the phone finds the TV, launches this app through the TV's multiscreen service (port 8001) and
// talks to it on the channel CHANNEL; the TV fetches and plays the stream itself with AVPlay.
//
// Phone -> TV (event "lumen", data = JSON):
//   {cmd:"login", server, username, password, os_key, subdl_key, langs, lang_table, auto_subs}
//       the TV keeps the account and subtitle settings, and finds subtitles itself like the PC/phone
//   {cmd:"play", url, title, sub, start (s), live (bool), id}
//   {cmd:"pause"} {cmd:"resume"} {cmd:"toggle"} {cmd:"seek", t (s)} {cmd:"seekby", d (s)}
//   {cmd:"stop"} {cmd:"audio", index} {cmd:"subs", index (-1 = off, 1000+ = downloaded)} {cmd:"hello", name} {cmd:"state"}
//   {cmd:"subdelay", d} {cmd:"subquery", title, year, tmdb, season, episode}
//   {cmd:"subsearch", title, season, episode} {cmd:"subpick", index} {cmd:"sublangs", langs}
// TV -> phone (event "state", broadcast, data = JSON):
//   {state:"idle"|"loading"|"playing"|"paused"|"ended"|"error", pos, dur, title, sub, id, live,
//    audio:[{index,label}], subs:[{index,label}], sub_sel, delay, sub_status, sub_busy,
//    online:[{provider,lang,release,downloads,hi}], error}
// ES5 only: older Tizen (3.0, 2017) web engines.
(function () {
    "use strict";
    var CHANNEL = "app.lumen.cast";
    var av = window.webapis && webapis.avplay;
    var $ = function (id) { return document.getElementById(id); };
    // development: logs to a listener on the PC that installed the app (tv/install.ps1 -DevLog)
    var DEVLOG = "";
    function log(t) {
        if (!DEVLOG) return;
        try { var x = new XMLHttpRequest(); x.open("POST", DEVLOG, true); x.send(String(t)); } catch (e) { /* ignore */ }
    }
    function esc(s) { return String(s == null ? "" : s).replace(/[&<>"]/g, function (c) { return { "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" }[c]; }); }
    function show(id, on) { var e = $(id); if (on) e.classList.remove("hidden"); else e.classList.add("hidden"); }
    function fmt(s) {
        s = Math.max(0, Math.floor(s));
        var h = Math.floor(s / 3600), m = Math.floor(s / 60) % 60, x = s % 60;
        var p = function (n) { return (n < 10 ? "0" : "") + n; };
        return h > 0 ? h + ":" + p(m) + ":" + p(x) : m + ":" + p(x);
    }
    function toast(t) {
        $("toast").textContent = t;
        show("toast", true);
        clearTimeout(toast.t);
        toast.t = setTimeout(function () { show("toast", false); }, 2600);
    }
    // provider tag in front of a name, as on the PC (xtream.rs tag_re): "4K-NF - The Child"
    var TAG_RE = /^\s*([A-Z0-9]{1,5}\+?(?:-[A-Z0-9]{1,5}\+?)*)\s*[-|:]\s*/;
    var SERVICES = { NF: "Netflix", AMZ: "Prime Video", "D+": "Disney+", "A+": "Apple TV+", "P+": "Paramount+", PRMT: "Paramount", UNV: "Universal", VP: "Viaplay",
        "DSC+": "Discovery+", NICK: "Nickelodeon", SKY: "Sky", PCOK: "Peacock", CR: "Crunchyroll", SHWT: "Showtime", "OSN+": "OSN+", MRVL: "Marvel", DWA: "DreamWorks", "007": "007" };
    // service name, 4K and CAM from the tag and name suffixes (xtream.rs badges)
    function badges(name) {
        var m = TAG_RE.exec(name || ""), low = String(name || "").toLowerCase();
        var b = { svc: "", uhd: low.indexOf("(4k)") >= 0, cam: low.indexOf("(cam)") >= 0 || low.indexOf("(telesync)") >= 0 };
        if (m) m[1].split("-").forEach(function (p) { if (p === "4K") b.uhd = true; else if (p === "CAM") b.cam = true; else if (!b.svc) b.svc = SERVICES[p] || ""; });
        return b;
    }
    // provider tags like "EN - ", "4K-NF - ", "PT | " off the front of a name
    function clean(n) {
        var out = String(n || "").replace(TAG_RE, "").trim();
        return out || String(n || "").trim();
    }
    function store(k, v) { try { if (v === undefined) return JSON.parse(localStorage.getItem("lumen." + k) || "null"); localStorage.setItem("lumen." + k, JSON.stringify(v)); } catch (e) { return null; } }

    // ================================================================ provider (Xtream Codes)
    var acc = store("acc"); // {server, username, password}
    var settings = store("set") || {};
    if (settings.autoplay === undefined) settings.autoplay = true;
    if (!settings.start) settings.start = "home";
    if (!settings.step) settings.step = 10;
    var VERSION = "0.2.1";
    var cat = { live: null, movies: null, series: null, liveCats: [], movieCats: [], seriesCats: [] };

    function api(extra, ok, fail) {
        var url = acc.server + "/player_api.php?username=" + encodeURIComponent(acc.username) + "&password=" + encodeURIComponent(acc.password) + (extra || "");
        var x = new XMLHttpRequest();
        x.open("GET", url, true);
        x.timeout = 60000;
        x.onload = function () {
            var d = null;
            try { d = JSON.parse(x.responseText); } catch (e) { /* bad json */ }
            if (x.status === 200 && d !== null) ok(d); else if (fail) fail("The server answered " + x.status);
        };
        x.onerror = x.ontimeout = function () { if (fail) fail("Can't reach the server"); };
        x.send();
    }
    function streamUrl(kind, id, ext) {
        var u = encodeURIComponent(acc.username), p = encodeURIComponent(acc.password);
        if (kind === "live") return acc.server + "/live/" + u + "/" + p + "/" + id + ".ts";
        return acc.server + "/" + (kind === "movie" ? "movie" : "series") + "/" + u + "/" + p + "/" + id + "." + (ext || "mp4");
    }
    function normServer(s) {
        s = String(s || "").trim().replace(/\/+$/, "");
        if (s && !/^https?:\/\//i.test(s)) s = "http://" + s;
        return s;
    }
    // keep only what the screens use (the lists can be tens of thousands long)
    function slimLive(a) { return a.map(function (x) { return { id: String(x.stream_id), name: x.name, icon: x.stream_icon || "", cat: String(x.category_id), epg: x.epg_channel_id || "" }; }); }
    function slimVod(a) { return a.map(function (x) { return { id: String(x.stream_id), name: x.name, icon: x.stream_icon || "", cat: String(x.category_id), ext: x.container_extension || "mp4", added: +x.added || 0, rating: +x.rating || 0, b: badges(x.name) }; }); }
    function slimSeries(a) { return a.map(function (x) { return { id: String(x.series_id), name: x.name, icon: x.cover || "", cat: String(x.category_id), added: +(x.last_modified || 0), rating: +x.rating || 0, plot: x.plot || "", genre: x.genre || "", year: x.releaseDate || x.release_date || "", b: badges(x.name) }; }); }
    function loadCatalog(done) {
        var left = 6;
        var one = function () { if (--left === 0 && done) done(); };
        var skip = function () { one(); };
        api("&action=get_live_categories", function (d) { cat.liveCats = d || []; one(); }, skip);
        api("&action=get_vod_categories", function (d) { cat.movieCats = d || []; one(); }, skip);
        api("&action=get_series_categories", function (d) { cat.seriesCats = d || []; one(); }, skip);
        api("&action=get_live_streams", function (d) { cat.live = slimLive(d || []); one(); }, skip);
        api("&action=get_vod_streams", function (d) { cat.movies = slimVod(d || []); one(); }, skip);
        api("&action=get_series", function (d) { cat.series = slimSeries(d || []); one(); }, skip);
    }

    // ================================================================ history (continue watching)
    var hist = store("hist") || [];
    function histKey(h) { return h.kind + ":" + h.id; }
    function record(h) {
        hist = hist.filter(function (x) { return histKey(x) !== histKey(h) && !(h.kind === "episode" && x.kind === "episode" && x.series_id === h.series_id); });
        h.t = Date.now();
        hist.unshift(h);
        if (hist.length > 60) hist.length = 60;
        store("hist", hist);
    }
    function resumeOf(kind, id) {
        for (var i = 0; i < hist.length; i++) if (hist[i].kind === kind && hist[i].id === id) return hist[i].pos || 0;
        return 0;
    }
    function continueList() {
        return hist.filter(function (h) { return h.kind !== "live" && h.dur > 0 && h.pos > 30 && h.pos < h.dur - 120; }).slice(0, 20);
    }

    // ================================================================ focus (spatial navigation with the remote)
    var screenEl = null, focused = null;
    function visible(el) { var r = el.getBoundingClientRect(); return r.width > 0 && r.height > 0; }
    function focusables() {
        var all = screenEl ? screenEl.querySelectorAll(".f") : [];
        var out = [];
        for (var i = 0; i < all.length; i++) if (visible(all[i])) out.push(all[i]);
        return out;
    }
    function focus(el) {
        if (!el) return;
        if (focused) focused.classList.remove("on");
        focused = el;
        el.classList.add("on");
        if (el.tagName === "INPUT") { /* the IME opens on Enter */ } else if (document.activeElement && document.activeElement.blur) document.activeElement.blur();
        keepInView(el);
        if (el.hasAttribute("data-sec") && el.getAttribute("data-sec") !== setSec) { setSec = el.getAttribute("data-sec"); paintSection(); }
    }
    // containers scroll by transform: .hs horizontally, .vs vertically, inside their parent
    function keepInView(el) {
        var n = el.parentNode;
        while (n && n !== document.body) {
            if (n.classList && (n.classList.contains("hs") || n.classList.contains("vs"))) {
                var horiz = n.classList.contains("hs");
                var box = n.parentNode.getBoundingClientRect(), r = el.getBoundingClientRect();
                var cur = +(n.getAttribute("data-off") || 0), pad = 60;
                if (horiz) {
                    if (r.right > box.right - pad) cur -= r.right - (box.right - pad);
                    if (r.left < box.left + pad) cur += (box.left + pad) - r.left;
                    cur = Math.min(0, cur);
                    n.style.transform = "translateX(" + cur + "px)";
                } else {
                    if (r.bottom > box.bottom - pad) cur -= r.bottom - (box.bottom - pad);
                    if (r.top < box.top + pad) cur += (box.top + pad) - r.top;
                    cur = Math.min(0, cur);
                    n.style.transform = "translateY(" + cur + "px)";
                }
                n.setAttribute("data-off", cur);
            }
            n = n.parentNode;
        }
    }
    function move(dir) {
        if (!focused || !visible(focused)) { var f0 = focusables(); if (f0.length) focus(f0[0]); return; }
        if (dir === "right" && focused.classList.contains("cat") && $("items")) {
            var items = $("items").querySelectorAll(".f"), fr = focused.getBoundingClientRect(), pick = null, bestD = 1e9;
            for (var q = 0; q < items.length; q++) {
                var ir = items[q].getBoundingClientRect();
                if (ir.bottom < 100 || ir.top > 1080) continue; // on screen only
                var dd = Math.abs((ir.top + ir.height / 2) - (fr.top + fr.height / 2)) + ir.left * 0.01;
                if (dd < bestD) { bestD = dd; pick = items[q]; }
            }
            focus(pick || items[0]);
            return;
        }
        var a = focused.getBoundingClientRect();
        var ax = a.left + a.width / 2, ay = a.top + a.height / 2;
        var best = null, bestScore = 1e9, list = focusables();
        for (var i = 0; i < list.length; i++) {
            var el = list[i];
            if (el === focused) continue;
            var b = el.getBoundingClientRect(), bx = b.left + b.width / 2, by = b.top + b.height / 2;
            var dx = bx - ax, dy = by - ay, main, cross;
            if (dir === "left") { if (b.right > a.left + 4) continue; main = -dx; cross = Math.abs(dy); }
            else if (dir === "right") { if (b.left < a.right - 4) continue; main = dx; cross = Math.abs(dy); }
            else if (dir === "up") { if (b.bottom > a.top + 4) continue; main = -dy; cross = Math.abs(dx); }
            else { if (b.top < a.bottom - 4) continue; main = dy; cross = Math.abs(dx); }
            var score = main + cross * (dir === "up" || dir === "down" ? 0.6 : 2.5);
            if (score < bestScore) { bestScore = score; best = el; }
        }
        if (best) focus(best);
        else if ((dir === "left" || dir === "right") && focused.closest && focused.closest(".hero")) stepHero(dir === "left" ? -1 : 1);
    }
    function setScreen(id) {
        ["login", "main", "details"].forEach(function (s) { show(s, s === id); });
        screenEl = id ? $(id) : null;
        focused = null;
    }

    // ================================================================ sign in
    function showLogin(msg) {
        setScreen("login");
        $("l-msg").textContent = msg || "";
        if (acc) { $("l-server").value = acc.server; $("l-user").value = acc.username; }
        // the phone scans this with Lumen's QR scanner, connects to this TV and signs it in
        var ip = "";
        try { ip = webapis.network.getIp(); } catch (e) { /* not on a TV */ }
        var name = "Samsung TV";
        try { name = webapis.productinfo.getRealModel() || name; } catch (e) { /* optional */ }
        qrDraw($("login-qr"), "lumen://tv?ip=" + encodeURIComponent(ip) + "&name=" + encodeURIComponent(name));
        focus($("l-server"));
    }
    function signIn(a, done) {
        acc = a;
        api("", function (d) {
            if (d && d.user_info && (d.user_info.auth === 1 || d.user_info.auth === "1")) {
                store("acc", acc);
                if (done) done(true);
            } else { if (done) done(false, "Wrong username or password"); }
        }, function (e) { if (done) done(false, e); });
    }
    function startApp() {
        setScreen("main");
        selectTab(settings.start || "home", true);
        if (!cat.movies) {
            loadCatalog(function () { if (tab === "home" || tab === "live" || tab === "movies" || tab === "series") selectTab(tab, false); });
        }
    }

    // ================================================================ main tabs (PC layout)
    var ICON = {
        live: "M 2 4 L 22 4 L 22 18 L 2 18 Z M 8 22 L 16 22",
        movies: "M 3 3 L 21 3 L 21 21 L 3 21 Z M 7 3 L 7 21 M 17 3 L 17 21",
        series: "M 3 3 L 10 3 L 10 10 L 3 10 Z M 14 3 L 21 3 L 21 10 L 14 10 Z M 3 14 L 10 14 L 10 21 L 3 21 Z M 14 14 L 21 14 L 21 21 L 14 21 Z",
        list: "M 12 2 L 15 9 L 22 9.5 L 16.5 14 L 18.5 21 L 12 17 L 5.5 21 L 7.5 14 L 2 9.5 L 9 9 Z",
        play: "M 0 0 L 12 7 L 0 14 Z",
        restart: "M 3 8 A 5 5 0 1 0 5 4 M 5 0 L 5 4 L 1 4"
    };
    function svg(d, vb) { return '<svg viewBox="' + (vb || "0 0 24 24") + '"><path d="' + d + '"/></svg>'; }
    var favs = store("favs") || []; // My list on this TV: {kind, id, name, icon}
    function isFav(kind, id) { for (var i = 0; i < favs.length; i++) if (favs[i].kind === kind && favs[i].id === id) return true; return false; }
    function toggleFav(kind, it) {
        if (isFav(kind, it.id)) favs = favs.filter(function (f) { return !(f.kind === kind && f.id === it.id); });
        else favs.unshift({ kind: kind, id: it.id, name: it.name, icon: it.icon });
        store("favs", favs);
        return isFav(kind, it.id);
    }
    var tab = "home";
    var view = { cats: [], catIndex: 0, items: [], sort: "", badge: "" };
    function topSel() { return document.querySelector("#topbar .sel") || document.querySelector(".tab"); }
    function selectTab(t, focusContent) {
        tab = t;
        var navs = document.querySelectorAll("#topbar [data-tab]");
        for (var i = 0; i < navs.length; i++) navs[i].classList.toggle("sel", navs[i].getAttribute("data-tab") === t);
        show("ambient", t === "home" && !!$("ambient").getAttribute("src"));
        var c = $("content");
        if (t === "home") renderHome(c);
        else if (t === "live" || t === "movies" || t === "series") renderBrowse(c, t);
        else if (t === "mylist") renderMyList(c);
        else if (t === "search") renderSearch(c);
        else renderSettings(c);
        if (focusContent) { var first = c.querySelector(".f"); focus(first || topSel()); }
    }
    // a card like the PC's: artwork, title and line under it; mode poster | land | chan | top
    function card(it, kind, mode, sub, prog, rank) {
        mode = mode || "poster";
        var rate = mode === "poster" || mode === "top" ? (it.rating > 0 && kind === "movie" ? '<div class="rate">★ ' + (+it.rating).toFixed(1) + "</div>" : "") : "";
        var bar = prog > 0 ? '<div class="prog"><i style="width:' + Math.round(prog * 100) + '%"></i></div>' : "";
        var name = kind === "live" ? it.name : clean(it.name);
        var art = '<div class="art"><div class="ph">' + esc(name) + "</div>" + (it.icon ? '<img src="' + esc(it.icon) + '" onerror="this.style.display=\'none\'">' : "") + rate + bar + "</div>";
        var body = art + '<div class="name">' + esc(name) + "</div>" + (sub ? '<div class="sub">' + esc(sub) + "</div>" : "");
        if (mode === "top") body = '<div class="num' + (rank >= 10 ? " two" : "") + '">' + rank + '</div><div class="body">' + body + "</div>";
        return '<div class="f card ' + mode + '" data-kind="' + kind + '" data-id="' + esc(it.id) + '">' + body + "</div>";
    }
    function row(title, html) { return html ? '<div class="row"><div class="row-title">' + esc(title) + '</div><div class="strip hs">' + html + "</div></div>" : ""; }
    function top(list, n, by) { return list.slice().sort(function (a, b) { return b[by] - a[by]; }).slice(0, n); }
    var HUES = [["#b8323a55", "#b8323a14"], ["#5b47c455", "#5b47c414"], ["#1f8a6355", "#1f8a6314"], ["#b0457e55", "#b0457e14"], ["#2f6fb055", "#2f6fb014"], ["#a07a2a55", "#a07a2a14"]];
    function catTiles(t) {
        var all = t === "movies" ? cat.movies : cat.series, list = t === "movies" ? cat.movieCats : cat.seriesCats;
        if (!all) return "";
        var count = {};
        all.forEach(function (x) { count[x.cat] = (count[x.cat] || 0) + 1; });
        return list.filter(function (c) { return count[String(c.category_id)]; })
            .sort(function (a, b) { return count[String(b.category_id)] - count[String(a.category_id)]; }).slice(0, 14)
            .map(function (c, i) {
                var h = HUES[i % HUES.length];
                return '<div class="f cattile" data-go="' + t + ":" + esc(c.category_id) + '" style="background:linear-gradient(130deg,' + h[0] + " 0%," + h[1] + ' 100%)">' + svg(ICON.movies) +
                    '<div class="tx"><div class="l">' + esc(c.category_name) + '</div><div class="s">' + count[String(c.category_id)].toLocaleString() + " titles</div></div></div>";
            }).join("");
    }
    // featured banner: recent, well rated movies with a backdrop (from get_vod_info)
    var featured = [], fIndex = 0, fTimer = null, fInfo = {};
    function pickFeatured() {
        if (!cat.movies || featured.length) return;
        featured = top(cat.movies, 80, "added").filter(function (m) { return m.rating >= 6; }).slice(0, 8);
        featured.forEach(function (m) {
            api("&action=get_vod_info&vod_id=" + m.id, function (d) {
                var inf = d && d.info || {};
                fInfo[m.id] = { bg: inf.backdrop_path && inf.backdrop_path[0] || inf.cover_big || "", plot: inf.plot || inf.description || "", genre: inf.genre || "", year: String(inf.releasedate || "").slice(0, 4), dur: inf.duration || "" };
                if (featured[fIndex] === m) paintHero();
            });
        });
    }
    function heroHtml() {
        if (!featured.length) return '<div class="hero"><div class="info"><div class="muted">' + (cat.movies ? "Loading highlights…" : "Loading your catalogue…") + "</div></div></div>";
        return '<div class="hero" id="hero"><img class="bg" id="hero-bg"><div class="s1"></div><div class="s2"></div><div class="info">' +
            '<div class="chips"><span class="chip">MOVIE</span><span class="chip rate" id="hero-rate"></span><span class="meta" id="hero-meta"></span></div>' +
            '<div class="t" id="hero-title"></div><div class="p" id="hero-plot"></div>' +
            '<div><div class="f btn primary" data-act="hero-play">' + svg(ICON.play, "0 0 12 14") + 'Play</div><div class="f btn" data-act="hero-details">Details</div></div></div></div>' +
            '<div class="dots" id="hero-dots">' + featured.map(function () { return "<i></i>"; }).join("") + "</div>";
    }
    function paintHero() {
        var m = featured[fIndex];
        if (!m || !$("hero")) return;
        var inf = fInfo[m.id] || {};
        var bg = inf.bg || m.icon;
        if ($("hero-bg").getAttribute("src") !== bg) $("hero-bg").src = bg;
        $("ambient").src = bg;
        show("ambient", tab === "home");
        $("hero-title").textContent = clean(m.name);
        $("hero-rate").textContent = m.rating > 0 ? "★ " + (+m.rating).toFixed(1) : "";
        $("hero-rate").style.display = m.rating > 0 ? "" : "none";
        $("hero-meta").textContent = [inf.year, inf.dur, inf.genre].filter(function (x) { return x; }).join("  ·  ");
        $("hero-plot").textContent = inf.plot || "";
        var dots = $("hero-dots").children;
        for (var i = 0; i < dots.length; i++) dots[i].className = i === fIndex ? "cur" : "";
    }
    function stepHero(d) {
        if (!featured.length) return;
        fIndex = (fIndex + d + featured.length) % featured.length;
        paintHero();
    }
    function quickTiles() {
        var q = [["live", "Live TV", (cat.live || []).length.toLocaleString() + " channels", "live", "#b8323a66", "#b8323a1a"],
                 ["movies", "Movies", (cat.movies || []).length.toLocaleString() + " titles", "movies", "#5b47c466", "#5b47c41a"],
                 ["series", "Series", (cat.series || []).length.toLocaleString() + " series", "series", "#1f8a6366", "#1f8a631a"],
                 ["mylist", "My list", favs.length + " saved", "list", "#b0457e66", "#b0457e1a"]];
        return '<div class="quick">' + q.map(function (x) {
            return '<div class="f qt" data-tab="' + x[0] + '" style="background:linear-gradient(120deg,' + x[4] + " 0%," + x[5] + ' 100%)">' +
                '<svg class="big" viewBox="0 0 24 24"><path d="' + ICON[x[3]] + '"/></svg><div class="ic">' + svg(ICON[x[3]]) + '</div><div class="tx"><div class="l">' + x[1] + '</div><div class="s">' + x[2] + "</div></div></div>";
        }).join("") + "</div>";
    }
    function renderHome(c) {
        pickFeatured();
        var h = heroHtml() + quickTiles();
        var cont = continueList().map(function (x) {
            var it = { id: x.id, name: x.kind === "episode" ? x.series_name : x.name, icon: x.icon };
            var sub = x.kind === "episode" ? "S" + x.season + " E" + x.episode + "  ·  " + Math.ceil((x.dur - x.pos) / 60) + " min left" : Math.ceil((x.dur - x.pos) / 60) + " min left";
            return card(it, "hist", "land", sub, x.pos / x.dur);
        }).join("");
        h += row("Continue watching", cont);
        if (cat.movies) {
            h += row("Top 10 movies", top(cat.movies.filter(function (m) { return m.added > 0; }), 10, "rating").map(function (m, i) { return card(m, "movie", "top", "", 0, i + 1); }).join(""));
            h += row("Recently added movies", top(cat.movies, 24, "added").map(function (m) { return card(m, "movie", "poster", m.year ? String(m.year).slice(0, 4) : ""); }).join(""));
            h += row("Browse movies by category", catTiles("movies"));
        }
        if (cat.series) {
            h += row("Top 10 series", top(cat.series, 10, "rating").map(function (m, i) { return card(m, "series", "top", "", 0, i + 1); }).join(""));
            h += row("Recently updated series", top(cat.series, 24, "added").map(function (m) { return card(m, "series", "poster", m.year ? String(m.year).slice(0, 4) : ""); }).join(""));
            h += row("Browse series by category", catTiles("series"));
        }
        var chans = favs.filter(function (f) { return f.kind === "live"; }), saved = favs.filter(function (f) { return f.kind !== "live"; });
        h += row("My channels", chans.map(function (f) { return card(f, "live", "chan"); }).join(""));
        h += row("My list", saved.map(function (f) { return card(findItem(f.kind, f.id) || f, f.kind); }).join(""));
        c.innerHTML = '<div class="scroll"><div class="vs">' + h + "</div></div>";
        paintHero();
        clearInterval(fTimer);
        fTimer = setInterval(function () {
            if (tab === "home" && screenEl === $("main") && !cur && !(focused && focused.closest && focused.closest(".hero"))) stepHero(1);
        }, 9000);
    }
    function catsOf(t) {
        var list = t === "live" ? cat.liveCats : t === "movies" ? cat.movieCats : cat.seriesCats;
        var all = t === "live" ? cat.live : t === "movies" ? cat.movies : cat.series;
        var count = {};
        (all || []).forEach(function (x) { count[x.cat] = (count[x.cat] || 0) + 1; });
        return [{ id: "", name: "All" }].concat(list.filter(function (x) { return count[String(x.category_id)]; }).map(function (x) { return { id: String(x.category_id), name: x.category_name }; }));
    }
    function renderBrowse(c, t, catId) {
        var title = t === "live" ? "Live TV" : t === "movies" ? "Movies" : "Series";
        var all = t === "live" ? cat.live : t === "movies" ? cat.movies : cat.series;
        if (!all) { c.innerHTML = '<div class="scroll"><div class="vs"><div class="page-title">' + title + '</div><div class="muted">Loading…</div></div></div>'; return; }
        view.cats = catsOf(t);
        if (view.tab !== t) { view.catIndex = 0; view.tab = t; view.sort = ""; view.badge = ""; }
        if (catId !== undefined) for (var i = 0; i < view.cats.length; i++) if (view.cats[i].id === String(catId)) view.catIndex = i;
        var ch = view.cats.map(function (k, i) { return '<div class="f cat' + (i === view.catIndex ? " sel" : "") + '" data-cat="' + i + '">' + esc(k.name) + "</div>"; }).join("");
        c.innerHTML = '<div class="split"><div class="cats"><div class="cats-title">' + title + '</div><div class="cats-label">CATEGORIES  ·  ' + (view.cats.length - 1) + '</div>' +
            '<div class="cats-list"><div class="cats-inner vs">' + ch + '</div></div></div><div class="items"><div class="items-inner vs" id="items"></div></div></div>';
        renderItems();
    }
    function pill(label, on, attr) { return '<div class="f pill' + (on ? " sel" : "") + '" ' + attr + ">" + esc(label) + "</div>"; }
    function renderItems() {
        var t = tab, all = t === "live" ? cat.live : t === "movies" ? cat.movies : cat.series;
        var k = view.cats[view.catIndex] || { id: "" };
        var inCat = k.id ? all.filter(function (x) { return x.cat === k.id; }) : all;
        if (settings.hideCam && t !== "live") inCat = inCat.filter(function (x) { return !(x.b && x.b.cam); });
        // services and 4K in this category, biggest first (the PC's badge filter)
        var counts = {}, uhd = 0;
        if (t !== "live") inCat.forEach(function (x) { if (x.b.svc) counts[x.b.svc] = (counts[x.b.svc] || 0) + 1; if (x.b.uhd) uhd++; });
        var svcs = Object.keys(counts).sort(function (a, b) { return counts[b] - counts[a]; });
        if (view.badge && view.badge !== "4K" && !counts[view.badge]) view.badge = "";
        if (view.badge === "4K" && !uhd) view.badge = "";
        view.badge = "";
        var list = inCat;
        var sort = view.sort || (t === "live" ? "" : "newest");
        if (sort === "newest") list = list.slice().sort(function (a, b) { return b.added - a.added; });
        else if (sort === "az") list = list.slice().sort(function (a, b) { return clean(a.name).localeCompare(clean(b.name)); });
        else if (sort === "rating") list = list.slice().sort(function (a, b) { return b.rating - a.rating; });
        view.items = list;
        var pills = '<div class="pills">' + (t === "live"
            ? pill("Default", sort === "", 'data-sort=""') + pill("A–Z", sort === "az", 'data-sort="az"')
            : pill("Newest", sort === "newest", 'data-sort="newest"') + pill("A–Z", sort === "az", 'data-sort="az"') + pill("Rating", sort === "rating", 'data-sort="rating"'));
        if (t !== "live" && (svcs.length || uhd)) {
            pills += '<span class="pill-sep"></span>' + pill("All", !view.badge, 'data-badge=""');
            svcs.forEach(function (n) { pills += pill(n + "  " + counts[n], view.badge === n, 'data-badge="' + esc(n) + '"'); });
            if (uhd) pills += pill("4K  " + uhd, view.badge === "4K", 'data-badge="4K"');
        }
        pills += "</div>";
        var shown = list.slice(0, 240), h;
        if (t === "live") {
            h = shown.map(function (x) {
                return '<div class="f chrow" data-kind="live" data-id="' + esc(x.id) + '">' + (x.icon ? '<img src="' + esc(x.icon) + '" onerror="this.style.visibility=\'hidden\'">' : '<img style="visibility:hidden">') +
                    '<div class="n">' + esc(x.name) + "</div></div>";
            }).join("");
        } else {
            h = '<div class="grid">' + shown.map(function (x) { return card(x, t === "movies" ? "movie" : "series", "poster", x.year ? String(x.year).slice(0, 4) : ""); }).join("") + "</div>";
        }
        var el = $("items");
        el.style.transform = ""; el.setAttribute("data-off", 0);
        el.innerHTML = '<div class="count">' + esc(k.name) + "  ·  " + list.length.toLocaleString() + (list.length > shown.length ? "  (first " + shown.length + ")" : "") + "</div>" + h;
    }
    function renderMyList(c) {
        var h = favs.length ? '<div class="grid">' + favs.map(function (f) { return f.kind === "live" ? card(f, "live", "chan") : card(findItem(f.kind, f.id) || f, f.kind); }).join("") + "</div>"
            : '<div class="muted">Nothing saved yet. Open a movie or series and choose My list.</div>';
        c.innerHTML = '<div class="scroll"><div class="vs"><div class="page-title">My list</div>' + h + "</div></div>";
    }
    function renderSearch(c) {
        c.innerHTML = '<div class="scroll"><div class="vs"><div class="page-title">Search</div><input id="q" class="f field search-input" placeholder="Channels, movies, series"><div id="results"></div></div></div>';
        $("q").addEventListener("input", function () { runSearch($("q").value); });
    }
    function runSearch(q) {
        q = String(q || "").trim().toLowerCase();
        var out = "";
        if (q.length >= 2) {
            var m = function (x) { return x.name && x.name.toLowerCase().indexOf(q) >= 0; };
            out += row("Channels", (cat.live || []).filter(m).slice(0, 40).map(function (x) { return card(x, "live", "chan"); }).join(""));
            out += row("Movies", (cat.movies || []).filter(m).slice(0, 40).map(function (x) { return card(x, "movie"); }).join(""));
            out += row("Series", (cat.series || []).filter(m).slice(0, 40).map(function (x) { return card(x, "series"); }).join(""));
            if (!out) out = '<div class="muted">Nothing found.</div>';
        }
        $("results").innerHTML = out;
    }
    // settings like the PC (ui/app.slint): sections with coloured icons, a header, grouped cards of rows
    var SECTIONS = [
        { id: "general", t: "General", c: "#4f7fe0", d: "Start page and what the lists show", icon: "M 2 10 L 12 2 L 22 10 M 5 8 L 5 22 L 19 22 L 19 8" },
        { id: "player", t: "Player", c: "#d0507f", d: "Playback and episodes", icon: "M 6 3 L 20 12 L 6 21 Z" },
        { id: "account", t: "Account", c: "#7a5bd0", d: "Your IPTV provider", icon: "M 12 3 A 4.5 4.5 0 1 0 12 12 A 4.5 4.5 0 1 0 12 3 M 3 22 Q 12 12 21 22" },
        { id: "data", t: "Data & about", c: "#6b7280", d: "What this TV keeps, and the version", icon: "M 12 2 A 10 10 0 1 0 12 22 A 10 10 0 1 0 12 2 M 12 10 L 12 17 M 12 6.5 L 12 7.5" }
    ];
    var setSec = "general";
    function setIcon(sec, big) { return '<span class="seticon' + (big ? " big" : "") + '" style="background:linear-gradient(140deg,' + sec.c + " 0%," + sec.c + 'aa 100%)">' + svg(sec.icon) + "</span>"; }
    function setRow(name, desc, right, last) {
        return '<div class="set-row' + (last ? " last" : "") + '"><div class="set-l"><div class="set-name">' + esc(name) + "</div>" + (desc ? '<div class="set-sub">' + desc + "</div>" : "") + '</div><div class="set-right">' + (right || "") + "</div></div>";
    }
    function toggle(key) { return '<div class="f toggle' + (settings[key] ? " is-on" : "") + '" data-toggle="' + key + '"><i></i></div>'; }
    function seg(key, opts) {
        return '<div class="seg">' + opts.map(function (o) { return '<div class="f segi' + (String(settings[key]) === String(o[0]) ? " sel" : "") + '" data-set="' + key + '" data-val="' + o[0] + '">' + esc(o[1]) + "</div>"; }).join("") + "</div>";
    }
    function group(title, rows) { return '<div class="set-group">' + title + '</div><div class="set-card">' + rows + "</div>"; }
    function sectionHtml(id) {
        var ip = "", model = "Samsung TV", tizenV = "";
        try { ip = webapis.network.getIp(); } catch (e) { /* not on a TV */ }
        try { model = webapis.productinfo.getRealModel() || model; } catch (e) { /* optional */ }
        try { tizenV = tizen.systeminfo.getCapability("http://tizen.org/feature/platform.version"); } catch (e) { /* optional */ }
        if (id === "general") return group("STARTUP", setRow("Open on", "The page shown when Lumen starts", seg("start", [["home", "Home"], ["live", "Live TV"], ["movies", "Movies"], ["series", "Series"], ["mylist", "My list"]]), true)) +
            group("LISTS", setRow("Hide cinema recordings", "Leave out CAM / Telesync copies in Movies and Series", toggle("hideCam"), true));
        if (id === "player") return group("EPISODES", setRow("Play the next episode", "Start the next episode when one ends", toggle("autoplay"), true)) +
            group("REMOTE", setRow("Skip forward and back", "How far the left and right buttons jump", seg("step", [[10, "10 s"], [30, "30 s"], [60, "1 min"]]), true));
        if (id === "account") return group("SIGNED IN", setRow(acc ? acc.username : "", esc(acc ? acc.server.replace(/^https?:\/\//, "") : "")) +
                setRow("Subscription", '<span id="acc-info">Checking…</span>', "") +
                setRow("Catalogue", (cat.live || []).length.toLocaleString() + " channels  ·  " + (cat.movies || []).length.toLocaleString() + " movies  ·  " + (cat.series || []).length.toLocaleString() + " series", '<div class="f sbtn" id="s-reload">Reload</div>', true)) +
            group("THIS TV", setRow("Sign out", "Forget the account on this TV (sign in again with your phone)", '<div class="f sbtn danger" id="s-out">Sign out</div>', true));
        return group("ON THIS TV", setRow("Continue watching", continueList().length + " in progress", '<div class="f sbtn" id="s-clear">Clear</div>') +
                setRow("My list", favs.length + " saved", '<div class="f sbtn" id="s-clearfav">Clear</div>', true)) +
            group("ABOUT", setRow("Lumen for Samsung TV", "Version " + VERSION + (tizenV ? "  ·  Tizen " + esc(tizenV) : ""), "", true));
    }
    function renderSettings(c) {
        var nav = SECTIONS.map(function (x) { return '<div class="f setnav' + (x.id === setSec ? " sel" : "") + '" data-sec="' + x.id + '">' + setIcon(x) + "<span>" + x.t + "</span></div>"; }).join("");
        c.innerHTML = '<div class="set-wrap"><div class="set-side"><div class="set-title">Settings</div>' + nav + '</div><div class="set-main"><div class="vs" id="set-main"></div></div></div>';
        paintSection();
    }
    function paintSection() {
        var sec = SECTIONS.filter(function (x) { return x.id === setSec; })[0];
        var el = $("set-main");
        if (!el) return;
        el.style.transform = ""; el.setAttribute("data-off", 0);
        el.innerHTML = '<div class="set-head">' + setIcon(sec, true) + '<div><div class="set-htitle">' + sec.t + '</div><div class="set-hsub">' + sec.d + "</div></div></div>" + sectionHtml(setSec);
        var navs = document.querySelectorAll(".setnav");
        for (var i = 0; i < navs.length; i++) navs[i].classList.toggle("sel", navs[i].getAttribute("data-sec") === setSec);
        if (setSec === "account" && acc) api("", function (d) {
            var u = d && d.user_info || {}, it = $("acc-info");
            if (!it) return;
            var exp = +u.exp_date ? new Date(+u.exp_date * 1000).toLocaleDateString() : "never";
            it.textContent = (u.status || "Active") + "  ·  expires " + exp + "  ·  " + (u.active_cons || 0) + " of " + (u.max_connections || 1) + " streams in use";
        }, function () { var it = $("acc-info"); if (it) it.textContent = "Couldn't reach the server"; });
    }

    // ================================================================ details (movie / series)
    var det = null; // {kind, item, info, seasons:{n:[eps]}, season}
    function findItem(kind, id) {
        var list = kind === "live" ? cat.live : kind === "movie" ? cat.movies : cat.series;
        for (var i = 0; list && i < list.length; i++) if (list[i].id === id) return list[i];
        return null;
    }
    function openDetails(kind, it) {
        det = { kind: kind, item: it, info: null, seasons: null, season: null };
        renderDetails();
        if (kind === "movie") {
            api("&action=get_vod_info&vod_id=" + it.id, function (d) { det.info = d && d.info || {}; if (det && det.item === it) renderDetails(true); });
        } else {
            api("&action=get_series_info&series_id=" + it.id, function (d) {
                if (!det || det.item !== it) return;
                det.info = d && d.info || {};
                det.seasons = {};
                var eps = d && d.episodes || {};
                Object.keys(eps).sort(function (a, b) { return a - b; }).forEach(function (s) { det.seasons[s] = eps[s]; });
                var keys = Object.keys(det.seasons);
                // the season of the last episode watched, else the first
                var last = null;
                for (var i = 0; i < hist.length; i++) if (hist[i].kind === "episode" && hist[i].series_id === it.id) { last = hist[i]; break; }
                det.season = last && det.seasons[last.season] ? String(last.season) : keys[0];
                renderDetails(true);
            });
        }
    }
    function nextEpisode(seriesId) {
        var last = null;
        for (var i = 0; i < hist.length; i++) if (hist[i].kind === "episode" && hist[i].series_id === seriesId) { last = hist[i]; break; }
        if (!det || !det.seasons) return null;
        var keys = Object.keys(det.seasons);
        if (!last) return { s: keys[0], i: 0, resume: 0 };
        var eps = det.seasons[last.season] || [];
        for (var j = 0; j < eps.length; j++) {
            if (String(eps[j].id) === last.id) {
                if (last.dur > 0 && last.pos < last.dur - 120) return { s: String(last.season), i: j, resume: last.pos };
                if (j + 1 < eps.length) return { s: String(last.season), i: j + 1, resume: 0 };
                var k = keys.indexOf(String(last.season));
                if (k + 1 < keys.length) return { s: keys[k + 1], i: 0, resume: 0 };
            }
        }
        return { s: keys[0], i: 0, resume: 0 };
    }
    function renderDetails(keepFocus) {
        var it = det.item, inf = det.info || {}, isSeries = det.kind === "series";
        var bg = inf.backdrop_path && inf.backdrop_path[0] || inf.cover_big || inf.movie_image || it.icon;
        var meta = [], year = inf.releasedate || inf.releaseDate || it.year || "";
        if (year) meta.push(String(year).slice(0, 4));
        if (inf.duration) meta.push(inf.duration);
        if (inf.genre || it.genre) meta.push(inf.genre || it.genre);
        if (+(inf.rating || it.rating) > 0) meta.push("★ " + (+(inf.rating || it.rating)).toFixed(1));
        var btns = "";
        if (!isSeries) {
            var r = resumeOf("movie", it.id);
            btns += '<div class="f btn primary" data-act="play">' + svg(ICON.play, "0 0 12 14") + (r > 30 ? "Continue from " + fmt(r) : "Play") + "</div>";
            if (r > 30) btns += '<div class="f btn" data-act="restart">' + svg(ICON.restart, "0 0 16 16") + "Start over</div>";
        } else if (det.seasons) {
            var nx = nextEpisode(it.id);
            if (nx) {
                var e = det.seasons[nx.s][nx.i];
                btns += '<div class="f btn primary" data-act="next">' + svg(ICON.play, "0 0 12 14") + (nx.resume > 30 ? "Continue" : "Play") + " S" + nx.s + " E" + (e.episode_num || nx.i + 1) + "</div>";
            }
        }
        var heart = '<svg viewBox="0 0 24 24"' + (isFav(det.kind, it.id) ? ' style="fill:currentColor"' : "") + '><path d="M12 20 L4.6 12.6 A4.4 4.4 0 0 1 12 6.4 A4.4 4.4 0 0 1 19.4 12.6 Z"/></svg>';
        btns += '<div class="f btn" data-act="fav">' + heart + (isFav(det.kind, it.id) ? "In My list" : "My list") + "</div>";
        var seasons = "";
        if (isSeries && det.seasons) {
            seasons = '<div class="seasons">' + Object.keys(det.seasons).map(function (s) { return '<div class="f season' + (s === det.season ? " sel" : "") + '" data-season="' + s + '">Season ' + s + "</div>"; }).join("") + "</div>";
        }
        var eps = "";
        if (isSeries && det.seasons && det.season) {
            eps = '<div class="eps"><div class="eps-inner hs">' + det.seasons[det.season].map(function (e, i) {
                var info = e.info || {}, pos = resumeOf("episode", String(e.id)), d = info.duration_secs || 0;
                var bar = pos > 0 && d > 0 ? '<div class="card"><div class="prog" style="position:absolute;left:12px;right:12px;bottom:8px"><i style="width:' + Math.round(100 * pos / d) + '%"></i></div></div>' : "";
                return '<div class="f ep" data-ep="' + i + '"><div class="im">' + (info.movie_image ? '<img src="' + esc(info.movie_image) + '" onerror="this.style.display=\'none\'">' : "") + "</div>" +
                    '<div class="t">' + (e.episode_num || i + 1) + ". " + esc(clean(e.title)) + '</div><div class="s">' + esc(info.duration || "") + "</div>" + (pos > 0 && d > 0 ? '<div class="pb"><i style="width:' + Math.round(100 * pos / d) + '%"></i></div>' : "") + "</div>";
            }).join("") + "</div></div>";
        }
        // "More like this" (movies; series have their episodes there): the same category, best rated first
        var more = "";
        if (!isSeries && cat.movies) {
            more = row("More like this", cat.movies.filter(function (x) { return x.cat === it.cat && x.id !== it.id; })
                .sort(function (a, b) { return (b.rating - a.rating) || (b.added - a.added); }).slice(0, 20)
                .map(function (x) { return card(x, "movie"); }).join(""));
        }
        var poster = it.icon || inf.movie_image || inf.cover;
        var people = (inf.director ? '<div class="d-people">Director: ' + esc(inf.director) + "</div>" : "") + (inf.cast || inf.actors ? '<div class="d-people">Cast: ' + esc(inf.cast || inf.actors) + "</div>" : "");
        $("details").innerHTML = (bg ? '<img class="d-bg" src="' + esc(bg) + '">' : "") + '<div class="d-shade"></div>' +
            (poster ? '<img class="d-poster" src="' + esc(poster) + '" onerror="this.style.display=\'none\'">' : "") +
            '<div class="d-body' + (poster ? " with-poster" : "") + '"><div class="chips"><span class="chip">' + (isSeries ? "SERIES" : "MOVIE") + "</span>" + (+(inf.rating || it.rating) > 0 ? '<span class="chip rate">★ ' + (+(inf.rating || it.rating)).toFixed(1) + "</span>" : "") +
            '<span class="meta">' + esc(meta.filter(function (x) { return x.charAt(0) !== "★"; }).join("  ·  ")) + "</span></div>" +
            '<div class="d-title">' + esc(clean(it.name)) + "</div>" +
            '<div class="d-plot">' + esc(inf.plot || inf.description || it.plot || (det.info ? "" : "Loading…")) + "</div>" +
            people + '<div class="d-btns">' + btns + "</div>" + seasons + "</div>" + eps + (more ? '<div class="d-more">' + more + "</div>" : "");
        var prevSel = keepFocus && focused && focused.getAttribute && (focused.getAttribute("data-act") || focused.getAttribute("data-season"));
        setScreen("details");
        var target = null;
        if (prevSel) target = $("details").querySelector('[data-act="' + prevSel + '"],[data-season="' + prevSel + '"]');
        focus(target || $("details").querySelector(".f"));
    }
    function playEpisode(s, i, resume) {
        var e = det.seasons[s][i], it = det.item;
        playItem({
            kind: "episode", id: String(e.id), ext: e.container_extension || "mp4", name: e.title, icon: it.icon,
            series_id: it.id, series_name: clean(it.name), season: +s, episode: +(e.episode_num || i + 1),
            title: clean(it.name), sub: "S" + s + " E" + (e.episode_num || i + 1) + " · " + clean(e.title)
        }, resume);
    }

    // ================================================================ player
    var cur = null, st = "idle", pos = 0, dur = 0, osdTimer = null, fromPhone = false, lastSave = 0;
    var back = "main"; // the screen to return to
    function paint() {
        if (!cur) return;
        $("title").textContent = cur.title || "";
        $("sub").textContent = cur.sub || "";
        var live = cur.live || !(dur > 0);
        $("bar").style.display = live ? "none" : "";
        $("times").style.display = live ? "none" : "";
        $("fill").style.width = dur > 0 ? (100 * pos / dur) + "%" : "0";
        $("pos").textContent = fmt(pos);
        $("dur").textContent = fmt(dur);
        $("osd-hint").textContent = cur.live ? "Up / down: change channel   ·   OK: buttons   ·   Back: hide" : "Left / right: skip   ·   Down: buttons   ·   Back: hide";
    }
    // controls: the seek bar (left/right seek) and a row of buttons below it (Down to reach them)
    var osdFocus = "bar"; // "bar" | "play" | "subs"
    function osdOn() { return !$("osd").classList.contains("hidden"); }
    function osdPaint() {
        if (cur && (cur.live || !(dur > 0)) && osdFocus === "bar") osdFocus = "play";
        $("bar").className = osdFocus === "bar" ? "on" : "";
        $("ob-play").className = "obtn" + (osdFocus === "play" ? " on" : "");
        $("ob-subs").className = "obtn wide" + (osdFocus === "subs" ? " on" : "");
        $("ob-play-ic").setAttribute("d", st === "paused" ? "M8 5 L19 12 L8 19 Z" : "M6.5 5 L10 5 L10 19 L6.5 19 Z M14 5 L17.5 5 L17.5 19 L14 19 Z");
    }
    function osd(on, focusTo) {
        if (focusTo) osdFocus = focusTo;
        else if (on && !osdOn()) osdFocus = "bar";
        show("osd", on && !!cur);
        osdPaint();
        clearTimeout(osdTimer);
        if (on && st === "playing") osdTimer = setTimeout(function () { show("osd", false); }, 6000);
    }
    function osdKey(k) {
        var live = cur.live || !(dur > 0), btns = ["play", "subs"], bi = btns.indexOf(osdFocus);
        switch (k) {
            case 37: case 39:
                if (osdFocus === "bar") seek(pos + (k === 39 ? 1 : -1) * (+settings.step || 10));
                else osd(true, btns[Math.max(0, Math.min(btns.length - 1, bi + (k === 39 ? 1 : -1)))]);
                return true;
            case 40: if (osdFocus === "bar") { osd(true, "play"); return true; } if (live) zap(1); return true;
            case 38: if (osdFocus !== "bar" && !live) { osd(true, "bar"); return true; } if (live) zap(-1); return true;
            case 13:
                if (osdFocus === "subs") openMenu();
                else { pause(st === "playing"); osd(true, osdFocus); }
                return true;
            case 10009: show("osd", false); return true;
        }
        return false;
    }
    function saveProgress() {
        if (!cur || !cur.h || cur.live) return;
        cur.h.pos = pos; cur.h.dur = dur;
        if (pos > 10) record(cur.h);
    }
    function closePlayer() {
        saveProgress();
        try { av.stop(); av.close(); } catch (e) { /* not open */ }
        var wasPhone = fromPhone;
        cur = null; st = "idle"; pos = 0; dur = 0; fromPhone = false;
        subsReset();
        show("osd", false); show("spin", false); show("idle", false);
        state();
        if (!acc) { showLogin(); return; }
        if (wasPhone && !screenEl) { startApp(); return; }
        setScreen(back);
        if (back === "details" && det) renderDetails(); else if (back === "main") selectTab(tab, true);
    }
    // h: history entry (kind, id, name, icon, series_*...), or the phone's play command
    function playItem(h, start, phone) {
        try { av.stop(); av.close(); } catch (e) { /* not open */ }
        if (!phone) back = screenEl ? screenEl.id : "main";
        fromPhone = !!phone;
        var url = phone ? h.url : streamUrl(h.kind, h.id, h.ext);
        cur = { h: phone ? null : h, title: h.title || clean(h.name), sub: h.sub || "", live: h.kind === "live" || !!h.live, id: h.id };
        st = "loading"; pos = start || 0; dur = 0;
        subsReset(); subClock(pos);
        setScreen(null);
        show("idle", !!phone); show("spin", true); paint(); osd(true); state();
        log("play " + (cur.live ? "live " : "") + cur.title);
        try {
            av.open(url);
            av.setDisplayRect(0, 0, 1920, 1080);
            av.setDisplayMethod("PLAYER_DISPLAY_MODE_LETTER_BOX");
            av.setListener({
                onbufferingstart: function () { show("spin", true); log("buffering"); },
                onbufferingcomplete: function () { show("spin", false); },
                oncurrentplaytime: function (ms) {
                    pos = ms / 1000; subClock(pos); paint();
                    if (Date.now() - lastSave > 20000) { lastSave = Date.now(); saveProgress(); }
                },
                onstreamcompleted: function () {
                    st = "ended"; state();
                    if (cur && cur.h) { cur.h.pos = dur; cur.h.dur = dur; record(cur.h); }
                    if (settings.autoplay && cur && cur.h && cur.h.kind === "episode" && det && det.seasons) { var nx = nextEpisode(cur.h.series_id); closePlayer(); if (nx && nx.resume === 0) { toast("Next episode"); playEpisode(nx.s, nx.i, 0); } return; }
                    closePlayer();
                },
                onsubtitlechange: function (duration, text) {
                    if (!subTextSeen) { subTextSeen = true; log("subtitle text from the player: " + String(text).slice(0, 80) + " (shown: " + (subSel >= 0 && subSel < 1000) + ")"); }
                    if (subSel < 0 || subSel >= 1000) return;
                    subText(subClean(String(text || "")));
                    clearTimeout(subTimer); subTimer = setTimeout(function () { subText(""); }, +duration || 3000);
                },
                onerror: function (e) { st = "error"; show("spin", false); toast("Can't play this: " + e); log("error " + e); state(String(e)); }
            });
            log("prepare");
            av.prepareAsync(function () {
                log("prepared, duration " + av.getDuration());
                dur = (av.getDuration() || 0) / 1000;
                if (!cur.live) readFileTracks(url);
                show("idle", false);
                var go = function () { av.play(); st = "playing"; subClock(pos); show("spin", false); paint(); osd(true); subsStart(); state(); };
                if (!cur.live && start > 5 && dur > 0) av.seekTo(Math.floor(start * 1000), go, go); else go();
            }, function (e) { st = "error"; show("spin", false); toast("Can't open this stream"); log("prepare error " + e); state(String(e)); });
        } catch (e) {
            st = "error"; show("spin", false); toast("Can't play this"); state(String(e));
        }
    }
    function seek(t) {
        if (!cur || cur.live || !(dur > 0)) return;
        t = Math.max(0, Math.min(dur - 2, t));
        pos = t; subClock(t); paint(); osd(true);
        try { av.seekTo(Math.floor(t * 1000), function () { state(); }, function () { /* ignore */ }); } catch (e) { /* not ready */ }
    }
    function pause(on) {
        if (!cur) return;
        try { if (on) { av.pause(); st = "paused"; } else { av.play(); st = "playing"; } } catch (e) { return; }
        subClock(pos);
        osd(true); state();
        if (on) saveProgress();
    }
    function zap(d) {
        if (!cur || !cur.live || !cur.h || !view.items.length || tab !== "live") return;
        var i = 0;
        for (; i < view.items.length; i++) if (view.items[i].id === cur.h.id) break;
        var nx = view.items[(i + d + view.items.length) % view.items.length];
        playItem({ kind: "live", id: nx.id, name: nx.name, icon: nx.icon, title: nx.name }, 0);
    }

    // ================================================================ subtitles
    // AVPlay doesn't draw text subtitles: built-in tracks arrive through onsubtitlechange, and
    // downloaded ones are parsed here; both go into #subtext. Online search and download work like
    // the PC/phone (src/subs.rs): OpenSubtitles + SubDL, same ranking, zips unpacked, encodings fixed.
    // When casting, the phone only shows this list and says what to pick.
    // Track numbers: built-in = AVPlay's TEXT index, downloaded = 1000 + position in ext.
    var subTextSeen = false, subManual = false, ext = [], subSel = -1, subDelay = 0, subTimer = null, clockPos = 0, clockAt = 0;
    // {os, subdl: API keys, langs: [our codes, in order], table: [{code, name, os, subdl}], auto}
    var subOpts = store("subopts") || {};
    var subQ = null, online = null, subStatus = "", subBusy = false, menuSel = 0, menuRows = [];
    function subTime(t) {
        var m = /(?:(\d+):)?(\d{1,2}):(\d{1,2})[,.](\d{1,3})/.exec(t);
        if (!m) return -1;
        var frac = m[4].length === 2 ? +m[4] / 100 : m[4].length === 1 ? +m[4] / 10 : +m[4] / 1000;
        return (+(m[1] || 0)) * 3600 + (+m[2]) * 60 + (+m[3]) + frac;
    }
    function subClean(t) { return t.replace(/\{[^}]*\}/g, "").replace(/\\N/gi, "\n").replace(/<[^>]*>/g, "").replace(/&nbsp;/g, " ").trim(); }
    // SRT, WebVTT and ASS/SSA to [{s, e, t}] sorted by start
    function parseSubs(text) {
        var out = [], lines = String(text).replace(/^\uFEFF/, "").replace(/\r/g, "").split("\n");
        if (/^\s*\[Script Info\]/i.test(text) || /\nDialogue:/.test(text)) {
            lines.forEach(function (l) {
                if (l.indexOf("Dialogue:") !== 0) return;
                var f = l.slice(9).split(",");
                if (f.length < 10) return;
                var t = subClean(f.slice(9).join(","));
                if (t) out.push({ s: subTime(f[1]), e: subTime(f[2]), t: t });
            });
        } else {
            for (var i = 0; i < lines.length; i++) {
                if (lines[i].indexOf("-->") < 0) continue;
                var p = lines[i].split("-->"), s = subTime(p[0]), e = subTime(p[1]), body = [];
                while (++i < lines.length && lines[i].trim() !== "") body.push(lines[i]);
                var t2 = subClean(body.join("\n"));
                if (s >= 0 && e >= 0 && t2) out.push({ s: s, e: e, t: t2 });
            }
        }
        out.sort(function (a, b) { return a.s - b.s; });
        return out;
    }
    function subText(t) {
        var el = $("subtext");
        if (el.textContent !== t) el.textContent = t;
        el.className = $("osd").classList.contains("hidden") ? "" : "raised";
    }
    // downloaded subtitles follow a clock smoothed between AVPlay's position updates
    function subTick() {
        if (subSel < 1000 || !ext[subSel - 1000]) return;
        var t = clockPos + (st === "playing" ? (Date.now() - clockAt) / 1000 : 0) - subDelay, cs = ext[subSel - 1000].cues, txt = [];
        for (var i = 0; i < cs.length && cs[i].s <= t; i++) if (cs[i].e > t) txt.push(cs[i].t);
        subText(txt.join("\n"));
    }
    function subClock(p) { clockPos = p; clockAt = Date.now(); }
    function subsReset() {
        fileTracks = null; ext = []; subSel = -1; subDelay = 0; subManual = false; online = null; subStatus = ""; subBusy = false; subQ = null;
        clearInterval(subTimer); subTimer = null; subText(""); show("submenu", false);
    }
    function subsChanged() { state(); renderMenu(); }
    function selectSub(i) {
        subSel = i; subText("");
        try {
            if (i >= 0 && i < 1000) { av.setSilentSubtitle(false); av.setSelectTrack("TEXT", i); } else av.setSilentSubtitle(true);
        } catch (e) { /* no stream */ }
        clearInterval(subTimer); subTimer = i >= 1000 ? setInterval(subTick, 150) : null;
        log("subs: selected " + i);
        subsChanged();
    }
    function addExt(label, text) {
        var cues = parseSubs(text);
        if (!cues.length) { subStatus = "That subtitle file is empty"; subsChanged(); return; }
        ext.push({ label: label, cues: cues });
        subStatus = "Loaded: " + label;
        selectSub(1000 + ext.length - 1);
        toast("Subtitles: " + label);
    }

    // ---- languages (the table comes from the phone/PC: config.rs LANGUAGES)
    function langRow(code) {
        var t = subOpts.table || [], c = String(code || "").toLowerCase();
        for (var i = 0; i < t.length; i++) if (t[i].code.toLowerCase() === c || t[i].os === c || t[i].subdl.toLowerCase() === c) return t[i];
        return null;
    }
    // a provider's language code -> ours (config.rs lang_from_provider)
    function fromProvider(p) {
        var r = langRow(p);
        if (r) return r.code;
        var low = String(p || "").toLowerCase();
        return low.indexOf("brazil") >= 0 ? "pt-BR" : low.indexOf("portug") >= 0 ? "pt-PT" : String(p || "");
    }
    // ISO 639-1/2 codes -> full names, as the PC shows them ("eng" -> "English")
    var ISO = { "bu": "Bulgarian", "cz": "Czech", "gr": "Greek", "in": "Indonesian", "iw": "Hebrew", "jp": "Japanese", "kr": "Korean", "dk": "Danish", "se": "Swedish", "cn": "Chinese", "ua": "Ukrainian", "esa": "Spanish (Latin America)", "es-419": "Spanish (Latin America)", "fra-ca": "French (Canada)", "fr-ca": "French (Canada)", "pt-pt": "Portuguese", "en": "English", "eng": "English", "pt": "Portuguese", "por": "Portuguese", "pob": "Portuguese (Brazil)", "pb": "Portuguese (Brazil)", "es": "Spanish", "spa": "Spanish", "fr": "French", "fre": "French", "fra": "French", "de": "German", "ger": "German", "deu": "German", "it": "Italian", "ita": "Italian", "nl": "Dutch", "dut": "Dutch", "nld": "Dutch", "pl": "Polish", "pol": "Polish", "ro": "Romanian", "rum": "Romanian", "ron": "Romanian", "tr": "Turkish", "tur": "Turkish", "ru": "Russian", "rus": "Russian", "ar": "Arabic", "ara": "Arabic", "el": "Greek", "gre": "Greek", "ell": "Greek", "bg": "Bulgarian", "bul": "Bulgarian", "zh": "Chinese", "chi": "Chinese", "zho": "Chinese", "ja": "Japanese", "jpn": "Japanese", "ko": "Korean", "kor": "Korean", "cs": "Czech", "cze": "Czech", "ces": "Czech", "sk": "Slovak", "slo": "Slovak", "slk": "Slovak", "hu": "Hungarian", "hun": "Hungarian", "hr": "Croatian", "hrv": "Croatian", "sr": "Serbian", "srp": "Serbian", "sl": "Slovenian", "slv": "Slovenian", "bs": "Bosnian", "bos": "Bosnian", "mk": "Macedonian", "mac": "Macedonian", "mkd": "Macedonian", "sq": "Albanian", "alb": "Albanian", "sqi": "Albanian", "uk": "Ukrainian", "ukr": "Ukrainian", "he": "Hebrew", "heb": "Hebrew", "fa": "Persian", "per": "Persian", "fas": "Persian", "hi": "Hindi", "hin": "Hindi", "bn": "Bengali", "ben": "Bengali", "ta": "Tamil", "tam": "Tamil", "te": "Telugu", "tel": "Telugu", "ur": "Urdu", "urd": "Urdu", "th": "Thai", "tha": "Thai", "vi": "Vietnamese", "vie": "Vietnamese", "id": "Indonesian", "ind": "Indonesian", "ms": "Malay", "may": "Malay", "msa": "Malay", "tl": "Filipino", "fil": "Filipino", "tgl": "Filipino", "sv": "Swedish", "swe": "Swedish", "no": "Norwegian", "nor": "Norwegian", "nob": "Norwegian", "nno": "Norwegian", "da": "Danish", "dan": "Danish", "fi": "Finnish", "fin": "Finnish", "is": "Icelandic", "ice": "Icelandic", "isl": "Icelandic", "et": "Estonian", "est": "Estonian", "lv": "Latvian", "lav": "Latvian", "lt": "Lithuanian", "lit": "Lithuanian", "ca": "Catalan", "cat": "Catalan", "eu": "Basque", "baq": "Basque", "eus": "Basque", "gl": "Galician", "glg": "Galician", "cy": "Welsh", "wel": "Welsh", "cym": "Welsh", "ga": "Irish", "gle": "Irish", "ka": "Georgian", "geo": "Georgian", "kat": "Georgian", "hy": "Armenian", "arm": "Armenian", "hye": "Armenian", "az": "Azerbaijani", "aze": "Azerbaijani", "kk": "Kazakh", "kaz": "Kazakh", "af": "Afrikaans", "afr": "Afrikaans", "sw": "Swahili", "swa": "Swahili", "am": "Amharic", "amh": "Amharic", "mt": "Maltese", "mlt": "Maltese", "lb": "Luxembourgish", "ltz": "Luxembourgish", "ml": "Malayalam", "mal": "Malayalam", "kn": "Kannada", "kan": "Kannada", "mr": "Marathi", "mar": "Marathi", "pa": "Punjabi", "pan": "Punjabi", "gu": "Gujarati", "guj": "Gujarati", "ne": "Nepali", "nep": "Nepali", "si": "Sinhala", "sin": "Sinhala", "km": "Khmer", "khm": "Khmer", "lo": "Lao", "lao": "Lao", "my": "Burmese", "bur": "Burmese", "mya": "Burmese", "mn": "Mongolian", "mon": "Mongolian", "yue": "Cantonese", "cmn": "Mandarin", "la": "Latin", "lat": "Latin", "eo": "Esperanto", "epo": "Esperanto", "und": "Unknown", "mul": "Multiple", "zxx": "None", "qaa": "Original" };
    // a track's or a result's language as a full name: our table first (pt-PT/pt-BR), then ISO codes
    function langName(code) {
        var r = langRow(code);
        if (r) return r.name;
        var c = String(code || "").toLowerCase().trim();
        if (!c) return "Unknown";
        var b = c.split(/[-_]/)[0], rest = c.slice(b.length + 1);
        if (rest === "br" && (b === "pt" || b === "por")) return "Portuguese (Brazil)";
        return ISO[c] || ISO[b] || code;
    }
    var THREE = { pt: "por pob", en: "eng", es: "spa", fr: "fre fra", de: "ger deu", it: "ita", nl: "dut nld", pl: "pol", ro: "rum ron", tr: "tur", ru: "rus", ar: "ara", el: "gre ell" };
    var LANG_NAMES = { portuguese: "pt", "português": "pt", portugues: "pt", english: "en", spanish: "es", "español": "es", french: "fr", "français": "fr", german: "de", deutsch: "de", italian: "it", pb: "pt" };
    // position of a built-in track's language ("por", "pt", "Portuguese"…) in the user's order, -1 = not wanted
    function langRank(l) {
        l = String(l || "").toLowerCase().trim();
        var b0 = l.split(/[-_ (]/)[0];
        if (LANG_NAMES[b0]) l = LANG_NAMES[b0]; else if (l.length > 3) l = b0;
        var langs = subOpts.langs || [];
        for (var i = 0; i < langs.length; i++) {
            var full = langs[i].toLowerCase(), b = full.split("-")[0];
            if (l === full || l === b || (" " + (THREE[b] || "") + " ").indexOf(" " + l + " ") >= 0) return i;
        }
        return -1;
    }

    // stream ready: a built-in track in the user's languages, else the best match online (if on).
    // Streams often report their tracks only a few seconds in: look again for ~12 s first.
    function subsStart(tries) {
        tries = tries || 0;
        if (!subOpts.auto || !cur || cur.live || subManual) { if (!tries && subSel < 0) try { av.setSilentSubtitle(true); } catch (e) { /* ignore */ } return; }
        var best = null, br = 99, all = tracks("TEXT");
        if (!tries) try { av.setSilentSubtitle(true); } catch (e) { /* ignore */ }
        all.forEach(function (t) { var r = langRank(t.lang); if (r >= 0 && r < br) { br = r; best = t; } });
        if (tries === 0) try { av.getTotalTrackInfo().forEach(function (t) { log("track " + t.type + " " + t.index + " " + t.extra_info); }); } catch (e) { /* ignore */ }
        if (tries === 0 || best) log("subs: " + all.length + " built in [" + all.map(function (t) { return t.lang; }).join(",") + "] try " + tries);
        if (best) { if (subSel !== best.index) selectSub(best.index); return; }
        var token = cur;
        if (tries < 6) setTimeout(function () { if (cur === token) subsStart(tries + 1); }, 2000);
        else if (!ext.length && !subBusy && !online) searchOnline(null, true);
    }
    // what to look for (subs.rs Query): the phone/PC sends it with what it casts, the TV knows its own items
    function query() {
        if (subQ) return subQ;
        if (!cur || cur.live) return null;
        var h = cur.h || {}, t = h.kind === "episode" ? h.series_name || cur.title : h.name || cur.title, year = 0;
        t = clean(String(t || "")).replace(/\bS\d{1,2}\s*E\d{1,3}\b.*$/i, "").replace(/\[[^\]]*\]/g, "").replace(/\((US|UK|MULTI|4K|HD|FHD|SD|VOSTFR|DUB|SUB)[^)]*\)/gi, "").trim();
        var m = /[(\s.](19\d\d|20\d\d)\)?\s*$/.exec(t);
        if (m) { year = +m[1]; t = t.slice(0, m.index); }
        subQ = { title: t.replace(/[-:|\s]+$/, "").trim(), year: year || +h.year || 0, tmdb: h.tmdb || "", season: h.season || 0, episode: h.episode || 0 };
        return subQ;
    }

    // ---- providers
    function xhr(method, url, headers, body, binary, ok, fail) {
        var x = new XMLHttpRequest(), shown = String(url).replace(/api_key=[^&]*/, "api_key=…");
        log("http " + method + " " + shown);
        x.open(method, url, true);
        Object.keys(headers || {}).forEach(function (k) { x.setRequestHeader(k, headers[k]); });
        if (binary) x.responseType = "arraybuffer";
        x.timeout = 30000;
        x.onload = function () {
            log("http " + x.status + " " + shown + (binary ? "" : " " + String(x.responseText).slice(0, 300)));
            if (binary) { if (x.status === 200) ok(x.response); else fail(httpErr(x.status)); return; }
            var v = null; try { v = JSON.parse(x.responseText); } catch (e) { /* not JSON */ }
            if (x.status === 200 && v) ok(v); else fail((v && (v.message || v.error)) || httpErr(x.status));
        };
        x.onerror = x.ontimeout = function () { log("http failed (status " + x.status + ") " + shown); fail("no connection"); };
        x.send(body || null);
    }
    function httpErr(c) { return c === 401 || c === 403 ? "API key refused" : c === 406 ? "daily download limit reached" : c === 429 ? "too many requests, wait a moment" : "HTTP " + c; }
    function osHeaders(json) { var h = { "Api-Key": subOpts.os, "X-User-Agent": "lumen v0.1", Accept: "application/json" }; if (json) h["Content-Type"] = "application/json"; return h; }
    function normTitle(t) { return String(t || "").toLowerCase().replace(/[^0-9a-z\u00c0-\u024f]/g, ""); }
    function searchOS(q, done) {
        var codes = [];
        (subOpts.langs || []).forEach(function (c) { var r = langRow(c); if (r && codes.indexOf(r.os) < 0) codes.push(r.os); });
        if (!codes.length) { done([]); return; }
        codes.sort();
        var ep = q.season > 0 && q.episode > 0, p = { languages: codes.join(",") };
        if (q.tmdb) p[ep ? "parent_tmdb_id" : "tmdb_id"] = q.tmdb; else { p.query = q.title.toLowerCase(); if (q.year && !ep) p.year = q.year; }
        if (ep) { p.season_number = q.season; p.episode_number = q.episode; }
        var qs = Object.keys(p).sort().map(function (k) { return k + "=" + encodeURIComponent(p[k]); }).join("&");
        xhr("GET", "https://api.opensubtitles.com/api/v1/subtitles?" + qs, osHeaders(false), null, false, function (v) {
            var wanted = normTitle(q.title), out = [];
            (v.data || []).forEach(function (d) {
                var a = d.attributes || {}, f = (a.files || [])[0];
                if (!f) return;
                // title searches are fuzzy: keep only matching titles (subs.rs)
                if (!q.tmdb && wanted) {
                    var fd = a.feature_details || {}, got = normTitle(fd.parent_title || fd.title || "");
                    if (got && got.indexOf(wanted) < 0 && !(wanted.indexOf(got) >= 0 && got.length * 10 >= wanted.length * 6)) return;
                }
                out.push({ provider: "OpenSubtitles", lang: fromProvider(a.language), release: a.release || f.file_name || "subtitle", dl: a.download_count || 0, hi: !!a.hearing_impaired, handle: String(f.file_id) });
            });
            done(out);
        }, function (e) { done([], "OpenSubtitles: " + e); });
    }
    function searchSubDL(q, done) {
        var codes = [];
        (subOpts.langs || []).forEach(function (c) { var r = langRow(c); if (r && codes.indexOf(r.subdl) < 0) codes.push(r.subdl); });
        if (!codes.length) { done([]); return; }
        var ep = q.season > 0 && q.episode > 0;
        var url = "https://api.subdl.com/api/v1/subtitles?api_key=" + encodeURIComponent(subOpts.subdl) + "&subs_per_page=30&languages=" + codes.join(",") + "&type=" + (ep ? "tv" : "movie");
        if (q.tmdb) url += "&tmdb_id=" + q.tmdb; else { url += "&film_name=" + encodeURIComponent(q.title); if (q.year && !ep) url += "&year=" + q.year; }
        if (ep) url += "&season_number=" + q.season + "&episode_number=" + q.episode;
        xhr("GET", url, {}, null, false, function (v) {
            done((v.subtitles || []).filter(function (s) { return s.url; }).map(function (s) {
                return { provider: "SubDL", lang: fromProvider(s.language || s.lang), release: s.release_name || s.name || "subtitle", dl: 0, hi: !!s.hi, handle: s.url };
            }));
        }, function (e) {
            if (/find/i.test(e)) done([]); else done([], "SubDL: " + e); // "can't find movie or tv" = no results
        });
    }
    // q: null = what's playing; else {title, season, episode} typed on the phone
    // auto: load the best result; beat (auto only): load it only if its language ranks better than that
    function searchOnline(manual, auto, beat) {
        var q = query();
        if (!q) { subStatus = "Online subtitles are for movies and episodes."; subsChanged(); return; }
        if (!subOpts.os && !subOpts.subdl) { subStatus = "No subtitle keys: connect the phone or PC once to bring them over."; subsChanged(); return; }
        if (manual) {
            var t = String(manual.title || "").trim();
            if (t && t !== q.title) { q.tmdb = ""; var m = /[(\s.](19\d\d|20\d\d)\)?\s*$/.exec(t); q.year = m ? +m[1] : 0; if (m) t = t.slice(0, m.index).trim(); q.title = t; }
            q.season = +manual.season || 0; q.episode = +manual.episode || 0;
        }
        log("subs search " + JSON.stringify(q) + " keys os=" + !!subOpts.os + " subdl=" + !!subOpts.subdl + " langs=" + (subOpts.langs || []).join(","));
        var token = cur, left = 2, results = [], errors = [];
        subBusy = true; subStatus = "Searching…"; online = []; subsChanged();
        var fin = function (r, err) {
            results = results.concat(r);
            if (err) errors.push(err);
            if (--left || cur !== token) return;
            var prio = function (l) { var i = (subOpts.langs || []).indexOf(l); return i < 0 ? 99 : i; };
            results.sort(function (a, b) { return prio(a.lang) - prio(b.lang) || (a.hi - b.hi) || (b.dl - a.dl); });
            online = results; subBusy = false;
            var per = [];
            results.forEach(function (r) { var f = per.filter(function (p) { return p.l === r.lang; })[0]; if (f) f.n++; else per.push({ l: r.lang, n: 1 }); });
            subStatus = results.length ? results.length + " found (" + per.map(function (p) { return p.l + ": " + p.n; }).join(", ") + ")" : "No subtitles found for these languages.";
            if (errors.length) subStatus += "  ·  " + errors.join("  ·  ");
            log("subs " + subStatus);
            subsChanged();
            if (auto && results.length && !subManual && (beat === undefined || prio(results[0].lang) < beat)) pickOnline(0, true);
        };
        if (subOpts.os) searchOS(q, fin); else fin([]);
        if (subOpts.subdl) searchSubDL(q, fin); else fin([]);
    }
    function pickOnline(i, auto) {
        var r = online && online[i], token = cur, q = query();
        if (!r) return;
        var label = langName(r.lang) + " · " + r.provider;
        subBusy = true; subStatus = "Downloading " + label + "…"; subsChanged();
        var fail = function (e) { if (cur !== token) return; subBusy = false; subStatus = e; subsChanged(); };
        var got = function (buf) {
            if (cur !== token) return;
            subBusy = false;
            try {
                var bytes = new Uint8Array(buf);
                if (bytes[0] === 0x50 && bytes[1] === 0x4b && bytes[2] === 3 && bytes[3] === 4) bytes = fromZip(bytes, q);
                if (!auto) subManual = true;
                addExt(label, decodeText(bytes, r.lang));
            } catch (e) { fail(String(e.message || e)); }
        };
        if (r.provider === "OpenSubtitles") {
            xhr("POST", "https://api.opensubtitles.com/api/v1/download", osHeaders(true), JSON.stringify({ file_id: +r.handle }), false, function (v) {
                if (!v.link) { fail("OpenSubtitles: " + (v.message || "download refused")); return; }
                xhr("GET", v.link, {}, null, true, got, function (e) { fail("OpenSubtitles download: " + e); });
            }, function (e) { fail("OpenSubtitles download: " + e); });
        } else {
            xhr("GET", /^http/.test(r.handle) ? r.handle : "https://dl.subdl.com" + r.handle, {}, null, true, got, function (e) { fail("SubDL download: " + e); });
        }
    }
    // bytes -> text: BOM, UTF-8, else the usual legacy codepage for the language (subs.rs to_utf8)
    function decodeText(b, lang) {
        var dec = function (enc, x) { return new TextDecoder(enc).decode(x); };
        if (b[0] === 0xef && b[1] === 0xbb && b[2] === 0xbf) return dec("utf-8", b.subarray(3));
        if (b[0] === 0xff && b[1] === 0xfe) return dec("utf-16le", b.subarray(2));
        if (b[0] === 0xfe && b[1] === 0xff) return dec("utf-16be", b.subarray(2));
        try { return new TextDecoder("utf-8", { fatal: true }).decode(b); } catch (e) { /* not UTF-8 */ }
        var base = String(lang || "").split("-")[0];
        var cp = { ru: "windows-1251", uk: "windows-1251", bg: "windows-1251", el: "windows-1253", tr: "windows-1254", pl: "windows-1250", ro: "windows-1250", cs: "windows-1250", hu: "windows-1250", hr: "windows-1250", ar: "windows-1256", he: "windows-1255" }[base];
        return dec(cp || "windows-1252", b);
    }
    // the subtitle file out of a zip, matching SxxEyy for episodes (subs.rs extract_from_zip)
    function fromZip(b, q) {
        var dv = new DataView(b.buffer, b.byteOffset, b.byteLength), eocd = -1;
        for (var i = b.length - 22; i >= Math.max(0, b.length - 66000); i--) if (dv.getUint32(i, true) === 0x06054b50) { eocd = i; break; }
        if (eocd < 0) throw new Error("bad archive");
        var n = dv.getUint16(eocd + 10, true), off = dv.getUint32(eocd + 16, true), best = null;
        var ep = q && q.season > 0 && q.episode > 0, tag = ep ? new RegExp("s0*" + q.season + "[ ._-]*e0*" + q.episode + "\\b|\\b0*" + q.season + "x0*" + q.episode + "\\b", "i") : null;
        for (var k = 0; k < n; k++) {
            var method = dv.getUint16(off + 10, true), csize = dv.getUint32(off + 20, true), size = dv.getUint32(off + 24, true);
            var nl = dv.getUint16(off + 28, true), xl = dv.getUint16(off + 30, true), cl = dv.getUint16(off + 32, true), lho = dv.getUint32(off + 42, true);
            var name = new TextDecoder("utf-8").decode(b.subarray(off + 46, off + 46 + nl)), low = name.toLowerCase();
            off += 46 + nl + xl + cl;
            var es = /\.srt$/.test(low) ? 3 : /\.(ass|ssa)$/.test(low) ? 2 : /\.(vtt|sub)$/.test(low) ? 1 : 0;
            if (!es || /\/$/.test(name)) continue;
            var score = es + (tag && tag.test(low) ? 10 : 0);
            if (!best || score > best.score || (score === best.score && size > best.size)) best = { score: score, size: size, method: method, csize: csize, lho: lho };
        }
        if (!best) throw new Error("archive has no subtitle file");
        var start = best.lho + 30 + dv.getUint16(best.lho + 26, true) + dv.getUint16(best.lho + 28, true), data = b.subarray(start, start + best.csize);
        if (best.method === 0) return data;
        if (best.method === 8) return inflate(data);
        throw new Error("unsupported archive");
    }
    // raw DEFLATE (RFC 1951) decoder
    function inflate(src) {
        var out = new Uint8Array(Math.max(1024, src.length * 4)), op = 0, bitbuf = 0, bitcnt = 0, ip = 0;
        function need(n) { if (op + n > out.length) { var o = new Uint8Array(Math.max(out.length * 2, op + n)); o.set(out); out = o; } }
        function bits(n) { while (bitcnt < n) { if (ip >= src.length) throw new Error("bad archive"); bitbuf |= src[ip++] << bitcnt; bitcnt += 8; } var v = bitbuf & ((1 << n) - 1); bitbuf >>>= n; bitcnt -= n; return v; }
        function build(lens, n) { var count = new Uint16Array(16), sym = new Uint16Array(n), offs = new Uint16Array(16), i; for (i = 0; i < n; i++) count[lens[i]]++; count[0] = 0; for (i = 1; i < 16; i++) offs[i] = offs[i - 1] + count[i - 1]; for (i = 0; i < n; i++) if (lens[i]) sym[offs[lens[i]]++] = i; return { count: count, sym: sym }; }
        function decode(h) { var code = 0, first = 0, index = 0; for (var len = 1; len < 16; len++) { code |= bits(1); var c = h.count[len]; if (code - c < first) return h.sym[index + (code - first)]; index += c; first += c; first <<= 1; code <<= 1; } throw new Error("bad archive"); }
        var LB = [3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131, 163, 195, 227, 258], LE = [0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0];
        var DB = [1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537, 2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577], DE = [0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13, 13];
        var fixedL = null, fixedD = null, last;
        do {
            last = bits(1);
            var type = bits(2), lh, dh, i;
            if (type === 0) {
                bitbuf = 0; bitcnt = 0;
                var len = src[ip] | (src[ip + 1] << 8); ip += 4;
                need(len); out.set(src.subarray(ip, ip + len), op); op += len; ip += len;
                continue;
            }
            if (type === 1) {
                if (!fixedL) { var l = new Uint8Array(288); for (i = 0; i < 144; i++) l[i] = 8; for (; i < 256; i++) l[i] = 9; for (; i < 280; i++) l[i] = 7; for (; i < 288; i++) l[i] = 8; fixedL = build(l, 288); var d = new Uint8Array(30); for (i = 0; i < 30; i++) d[i] = 5; fixedD = build(d, 30); }
                lh = fixedL; dh = fixedD;
            } else if (type === 2) {
                var hl = bits(5) + 257, hd = bits(5) + 1, hc = bits(4) + 4, ORD = [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15], cl = new Uint8Array(19);
                for (i = 0; i < hc; i++) cl[ORD[i]] = bits(3);
                var ch = build(cl, 19), lens = new Uint8Array(hl + hd);
                for (i = 0; i < hl + hd;) {
                    var sy = decode(ch);
                    if (sy < 16) lens[i++] = sy;
                    else { var rep = 0, val = 0; if (sy === 16) { val = lens[i - 1]; rep = 3 + bits(2); } else if (sy === 17) rep = 3 + bits(3); else rep = 11 + bits(7); while (rep--) lens[i++] = val; }
                }
                lh = build(lens.subarray(0, hl), hl); dh = build(lens.subarray(hl), hd);
            } else throw new Error("bad archive");
            for (;;) {
                var s = decode(lh);
                if (s < 256) { need(1); out[op++] = s; }
                else if (s === 256) break;
                else {
                    s -= 257; var n = LB[s] + bits(LE[s]), ds = decode(dh), dist = DB[ds] + bits(DE[ds]);
                    need(n); for (var j = 0; j < n; j++, op++) out[op] = out[op - dist];
                }
            }
        } while (!last);
        return out.subarray(0, op);
    }

    // ---- the subtitle panel (Up / Down in the player): built-in, downloaded, delay, online
    var menuTab = "subs"; // "subs" | "online" | "audio"
    function audioSel() {
        try { var c = av.getCurrentStreamInfo(); for (var i = 0; i < c.length; i++) if (c[i].type === "AUDIO") return c[i].index; } catch (e) { /* no stream */ }
        return -1;
    }
    function renderMenu() {
        var el = $("submenu");
        if (el.classList.contains("hidden")) return;
        var vod = cur && !cur.live, tabs = vod ? ["subs", "online", "audio"] : ["subs", "audio"], names = { subs: "Subtitles", online: "Online", audio: "Audio" };
        if (tabs.indexOf(menuTab) < 0) menuTab = "subs";
        menuRows = [{ tabs: tabs }];
        var h = '<div class="sm-h">Subtitles &amp; audio</div><div class="sm-tabs">' + tabs.map(function (t) {
            return '<div class="sm-tab' + (t === menuTab ? " sel" : "") + (menuSel === 0 && t === menuTab ? " on" : "") + '">' + names[t] + "</div>";
        }).join("") + "</div>";
        var row = function (act, label, small, sel) { menuRows.push(act); return '<div class="sm-r' + (sel ? " sel" : "") + (menuRows.length - 1 === menuSel ? " on" : "") + '">' + esc(label) + (small ? "<small>" + esc(small) + "</small>" : "") + "</div>"; };
        if (menuTab !== "audio" && subStatus) h += '<div class="sm-st">' + esc(subStatus) + "</div>";
        if (menuTab === "subs") {
            h += row({ sub: -1 }, "Off", "", subSel === -1);
            tracks("TEXT").forEach(function (t) { h += row({ sub: t.index }, langName(t.label), "Built in", subSel === t.index); });
            ext.forEach(function (x, i) { h += row({ sub: 1000 + i }, x.label, "Downloaded", subSel === 1000 + i); });
            if (subSel >= 1000) h += row({ delay: true }, "Delay  " + (subDelay > 0 ? "+" : "") + subDelay.toFixed(1) + " s", "Left / right: -/+ 0.5 s  ·  subtitles early? press right", false);
        } else if (menuTab === "online") {
            h += row({ search: true }, subBusy ? "Searching…" : online ? "Search again" : "Search online", query() ? query().title + (query().season ? "  ·  S" + query().season + " E" + query().episode : "") : "", false);
            (online || []).slice(0, 40).forEach(function (r, i) { h += row({ online: i }, r.release, langName(r.lang) + "  ·  " + r.provider + (r.dl ? "  ·  " + r.dl + " downloads" : "") + (r.hi ? "  ·  SDH" : ""), false); });
        } else {
            var as = audioSel();
            tracks("AUDIO").forEach(function (t) { h += row({ audio: t.index }, langName(t.label), "", as === t.index); });
        }
        el.innerHTML = h;
        if (menuSel >= menuRows.length) { menuSel = menuRows.length - 1; renderMenu(); return; }
        var on = el.querySelector(".sm-r.on");
        el.scrollTop = on ? Math.max(0, on.offsetTop - 400) : 0;
    }
    function openMenu() { menuSel = 0; menuTab = "subs"; show("submenu", true); show("osd", false); renderMenu(); }
    function menuKey(k) {
        var act = menuRows[menuSel] || {};
        switch (k) {
            case 38: menuSel = Math.max(0, menuSel - 1); break;
            case 40: menuSel = Math.min(menuRows.length - 1, menuSel + 1); break;
            case 37: case 39:
                if (act.tabs) { var ti = act.tabs.indexOf(menuTab); menuTab = act.tabs[Math.max(0, Math.min(act.tabs.length - 1, ti + (k === 39 ? 1 : -1)))]; if (menuTab === "online" && !online && !subBusy) searchOnline(null, false); }
                else if (act.delay) { subDelay += k === 39 ? 0.5 : -0.5; subTick(); state(); }
                break;
            case 13:
                if (act.audio !== undefined) { try { av.setSelectTrack("AUDIO", act.audio); } catch (e) { /* ignore */ } state(); }
                if (act.sub !== undefined) { subManual = true; selectSub(act.sub); }
                else if (act.search) searchOnline(null, false);
                else if (act.online !== undefined && !subBusy) pickOnline(act.online, false);
                break;
            case 10009: show("submenu", false); return;
            default: return;
        }
        renderMenu();
    }

    // ================================================================ cast channel (phone)
    var ws = null, retry = 0;
    function send(event, data) {
        if (ws && ws.readyState === 1) ws.send(JSON.stringify({ method: "ms.channel.emit", params: { event: event, data: JSON.stringify(data), to: "broadcast" } }));
    }
    // Samsung's player lists at most 32 tracks (video + audio + subtitles), so a file with many
    // subtitles loses the rest (often Portuguese). The file's own header (Matroska Tracks) lists them
    // all, in the same order as the player's indexes: read it and offer every track.
    var fileTracks = null; // [{index, type: "VIDEO"|"AUDIO"|"TEXT", lang, name, forced}]
    function readFileTracks(url) {
        var token = cur, x = new XMLHttpRequest();
        x.open("GET", url, true);
        x.setRequestHeader("Range", "bytes=0-1048575");
        x.responseType = "arraybuffer";
        x.timeout = 20000;
        x.onload = function () {
            if (cur !== token || (x.status !== 206 && x.status !== 200)) { log("file header: HTTP " + x.status); return; }
            try { fileTracks = parseMkvTracks(new Uint8Array(x.response)); } catch (e) { log("file header: " + e); return; }
            log("file header: " + (fileTracks ? fileTracks.length + " tracks: " + fileTracks.map(function (t) { return t.index + ":" + t.type + ":" + t.lang + (t.name ? "(" + t.name + ")" : ""); }).join(" ") : "no Matroska tracks"));
            if (fileTracks) { subsChanged(); if (!subManual) subsStart(1); }
        };
        x.onerror = x.ontimeout = function () { log("file header: failed"); };
        try { x.send(); } catch (e) { /* ignore */ }
    }
    function parseMkvTracks(b) {
        var p = 0;
        function vint(keepMarker) {
            var first = b[p], len = 1, mask = 0x80;
            while (len <= 8 && !(first & mask)) { len++; mask >>= 1; }
            if (len > 8 || p + len > b.length) throw new Error("bad header");
            var v = keepMarker ? first : first & (mask - 1), allOnes = (first & (mask - 1)) === mask - 1;
            for (var i = 1; i < len; i++) { v = v * 256 + b[p + i]; if (b[p + i] !== 255) allOnes = false; }
            p += len;
            return keepMarker ? v : (allOnes ? -1 : v);
        }
        function str(s0, n) { var o = ""; for (var i = s0; i < s0 + n && b[i]; i++) o += String.fromCharCode(b[i]); try { return decodeURIComponent(escape(o)); } catch (e) { return o; } }
        function uint(s0, n) { var v = 0; for (var i = s0; i < s0 + n; i++) v = v * 256 + b[i]; return v; }
        if (vint(true) !== 0x1A45DFA3) return null; // not Matroska
        var hs = vint(false); p += hs;
        if (vint(true) !== 0x18538067) return null; // Segment
        vint(false);
        while (p < b.length - 8) {
            var id = vint(true), size = vint(false), start = p;
            if (id === 0x1654AE6B) { // Tracks
                var end = size < 0 ? b.length : Math.min(b.length, start + size), out = [];
                if (start + size > b.length) throw new Error("tracks past the first MB");
                while (p < end) {
                    var eid = vint(true), esz = vint(false), es = p;
                    if (eid === 0xAE) { // TrackEntry
                        var t = { index: out.length, type: "", lang: "eng", name: "", forced: false };
                        while (p < es + esz) {
                            var fid = vint(true), fsz = vint(false), fs = p;
                            if (fid === 0x83) { var ty = uint(fs, fsz); t.type = ty === 1 ? "VIDEO" : ty === 2 ? "AUDIO" : ty === 0x11 ? "TEXT" : "OTHER"; }
                            else if (fid === 0x22B59C) t.lang = str(fs, fsz);
                            else if (fid === 0x22B59D) t.bcp = str(fs, fsz);
                            else if (fid === 0x536E) t.name = str(fs, fsz);
                            else if (fid === 0x55AA) t.forced = uint(fs, fsz) === 1;
                            p = fs + fsz;
                        }
                        if (t.bcp) t.lang = t.bcp;
                        out.push(t);
                    }
                    p = es + esz;
                }
                return out;
            }
            if (size < 0) return null;
            p = start + size;
        }
        throw new Error("no tracks in the first MB");
    }
    // a track's name as the PC shows it, without the code: "English", "English (SDH)", "Portuguese (Forced)"
    function trackLabel(lang, name, forced) {
        var n = langName(lang), extra = String(name || "").trim();
        if (extra && extra.toLowerCase() !== n.toLowerCase() && extra.toLowerCase() !== String(lang).toLowerCase()) n += " (" + extra + ")";
        else if (forced) n += " (Forced)";
        return n;
    }
    // every track of a kind: the player's list plus the ones only the file header has; for subtitles
    // the user's languages first (in their order), then the rest in file order
    function tracks(kind) {
        var out = [], seen = {};
        try {
            var all = av.getTotalTrackInfo();
            for (var i = 0; i < all.length; i++) {
                if (all[i].type !== kind) continue;
                var label = "";
                try { var x = JSON.parse(all[i].extra_info); label = String(x.language || x.track_lang || x.lang || "").trim(); } catch (e) { /* not JSON */ }
                seen[all[i].index] = true;
                out.push({ index: all[i].index, lang: label, label: label ? langName(label) : (kind === "AUDIO" ? "Audio " : "Subtitle ") + (out.length + 1) });
            }
        } catch (e) { /* no stream yet */ }
        if (fileTracks) {
            var byIdx = {};
            out.forEach(function (t) { byIdx[t.index] = t; });
            fileTracks.forEach(function (f) {
                if (f.type !== kind) return;
                var t = byIdx[f.index];
                if (t) { t.lang = f.lang; t.label = trackLabel(f.lang, f.name, f.forced); }
                else out.push({ index: f.index, lang: f.lang, label: trackLabel(f.lang, f.name, f.forced), hidden: true });
            });
        }
        out.sort(function (a, b) { return a.index - b.index; });
        if (kind === "TEXT") {
            var rank = function (t) { var r = langRank(t.lang); return r < 0 ? 99 : r; };
            out.sort(function (a, b) { return rank(a) - rank(b) || a.index - b.index; });
        }
        return out;
    }
    function state(err) {
        var playing = st === "playing" || st === "paused";
        send("state", {
            state: st, pos: pos, dur: dur, error: err || "",
            title: cur ? cur.title : "", sub: cur ? cur.sub : "", id: cur ? cur.id : "", live: cur ? !!cur.live : false,
            audio: playing ? tracks("AUDIO").map(function (t) { return { index: t.index, label: langName(t.label) }; }) : [], sub_sel: subSel, delay: subDelay,
            subs: playing ? tracks("TEXT").map(function (t) { return { index: t.index, label: langName(t.label) }; }).concat(ext.map(function (x, i) { return { index: 1000 + i, label: x.label + " (downloaded)" }; })) : [],
            sub_status: subStatus, sub_busy: subBusy,
            online: (online || []).slice(0, 60).map(function (r) { return { provider: r.provider, lang: r.lang, release: r.release, downloads: r.dl, hi: r.hi }; })
        });
    }
    function connect() {
        ws = new WebSocket("ws://127.0.0.1:8001/api/v2/channels/" + CHANNEL + "?name=" + btoa("Lumen TV"));
        ws.onopen = function () { retry = 0; log("channel open"); state(); };
        ws.onclose = function () {
            setTimeout(connect, Math.min(10000, 1000 * Math.pow(2, retry++)));
        };
        ws.onerror = function () { /* onclose follows */ };
        ws.onmessage = function (m) {
            var msg;
            try { msg = JSON.parse(m.data); } catch (e) { return; }
            if (msg.event === "ms.channel.clientConnect") { toast("Phone connected"); state(); }
            else if (msg.event === "lumen") {
                var d = msg.data;
                if (typeof d === "string") { try { d = JSON.parse(d); } catch (e) { return; } }
                handle(d || {});
            }
        };
    }
    function handle(d) {
        log("cmd " + d.cmd);
        switch (d.cmd) {
            case "hello": toast((d.name || "Phone") + " connected"); state(); break;
            case "login":
                if (d.os_key !== undefined) { subOpts = { os: d.os_key || "", subdl: d.subdl_key || "", langs: d.langs || [], table: d.lang_table || [], auto: !!d.auto_subs }; store("subopts", subOpts); }
                var a = { server: normServer(d.server), username: d.username, password: d.password };
                if (!acc || acc.server !== a.server || acc.username !== a.username || acc.password !== a.password) {
                    signIn(a, function (ok) {
                        if (ok) { toast("Signed in with your phone"); cat = { live: null, movies: null, series: null, liveCats: [], movieCats: [], seriesCats: [] }; if (!cur) startApp(); else loadCatalog(null); }
                    });
                }
                break;
            case "play": if (d.url) playItem({ url: d.url, title: d.title, sub: d.sub, live: d.live, id: d.id }, d.start || 0, true); break;
            case "pause": pause(true); break;
            case "resume": pause(false); break;
            case "toggle": pause(st === "playing"); break;
            case "seek": seek(+d.t || 0); break;
            case "seekby": seek(pos + (+d.d || 0)); break;
            case "stop": closePlayer(); break;
            case "audio": try { av.setSelectTrack("AUDIO", d.index); toast("Audio changed"); } catch (e) { /* ignore */ } state(); break;
            case "subs": subManual = true; selectSub(+d.index); break;
            case "subdelay": subDelay += +d.d || 0; subTick(); state(); renderMenu(); break;
            case "subquery": subQ = { title: d.title || "", year: +d.year || 0, tmdb: d.tmdb || "", season: +d.season || 0, episode: +d.episode || 0 }; break;
            // the phone as a remote for the online search: the TV searches and downloads
            case "subsearch": searchOnline({ title: d.title, season: d.season, episode: d.episode }, false); break;
            case "subpick": if (!subBusy) pickOnline(+d.index, false); break;
            case "sublangs": subOpts.langs = d.langs || subOpts.langs; store("subopts", subOpts); searchOnline(null, false); break;
            case "state": state(); break;
        }
    }

    // ================================================================ remote keys
    var KEYS = ["ColorF0Red", "ColorF3Blue", "MediaPlayPause", "MediaPlay", "MediaPause", "MediaStop", "MediaFastForward", "MediaRewind", "ChannelUp", "ChannelDown"];
    try { KEYS.forEach(function (k) { tizen.tvinputdevice.registerKey(k); }); } catch (e) { /* not on a TV */ }
    function enter() {
        var el = focused;
        if (!el) return;
        if (el.tagName === "INPUT") { el.focus(); return; }
        if (el.id === "l-go") {
            var a = { server: normServer($("l-server").value), username: $("l-user").value.trim(), password: $("l-pass").value };
            if (!a.server || !a.username) { $("l-msg").textContent = "Fill in the server and username."; return; }
            $("l-msg").textContent = "Signing in…";
            signIn(a, function (ok, err) { if (ok) startApp(); else $("l-msg").textContent = err || "Couldn't sign in"; });
            return;
        }
        if (el.hasAttribute("data-tab")) { selectTab(el.getAttribute("data-tab"), el.closest("#topbar") ? false : true); if (el.closest("#topbar")) { var f1 = $("content").querySelector(".f"); if (f1) focus(f1); } return; }
        if (el.hasAttribute("data-go")) { var g = el.getAttribute("data-go").split(":"); tab = g[0]; selectTab(g[0], false); renderBrowse($("content"), g[0], g[1]); var it0 = $("items").querySelector(".f"); focus(it0 || topSel()); return; }
        if (el.hasAttribute("data-sort") || el.hasAttribute("data-badge")) {
            if (el.hasAttribute("data-sort")) view.sort = el.getAttribute("data-sort") || (tab === "live" ? "" : "newest");
            else view.badge = el.getAttribute("data-badge");
            var key = el.hasAttribute("data-sort") ? '[data-sort="' + el.getAttribute("data-sort") + '"]' : '[data-badge="' + el.getAttribute("data-badge") + '"]';
            renderItems();
            focus($("items").querySelector(key) || $("items").querySelector(".f"));
            return;
        }
        if (el.classList.contains("cat")) {
            view.catIndex = +el.getAttribute("data-cat");
            view.badge = "";
            var cs = document.querySelectorAll(".cat");
            for (var i = 0; i < cs.length; i++) cs[i].classList.toggle("sel", i === view.catIndex);
            renderItems();
            var first = $("items").querySelector(".f");
            if (first) focus(first);
            return;
        }
        var kind = el.getAttribute("data-kind"), id = el.getAttribute("data-id");
        if (kind === "live") { var ch = findItem("live", id); if (ch) playItem({ kind: "live", id: ch.id, name: ch.name, icon: ch.icon, title: ch.name }, 0); return; }
        if (kind === "movie" || kind === "series") { var it = findItem(kind, id); if (it) openDetails(kind, it); return; }
        if (kind === "hist") {
            var h = null;
            for (var j = 0; j < hist.length; j++) if (hist[j].id === id) { h = hist[j]; break; }
            if (!h) return;
            if (h.kind === "episode") { var s = findItem("series", h.series_id) || { id: h.series_id, name: h.series_name, icon: h.icon }; openDetails("series", s); }
            else { var mv = findItem("movie", h.id); if (mv) openDetails("movie", mv); else playItem(h, h.pos); }
            return;
        }
        var act = el.getAttribute("data-act");
        if (act === "hero-play" || act === "hero-details") {
            var fm = featured[fIndex];
            if (!fm) return;
            if (act === "hero-details") { openDetails("movie", fm); return; }
            playItem({ kind: "movie", id: fm.id, ext: fm.ext, name: fm.name, icon: fm.icon, title: clean(fm.name) }, resumeOf("movie", fm.id));
            return;
        }
        if (act === "fav") { var on = toggleFav(det.kind, det.item); toast(on ? "Added to My list" : "Removed from My list"); renderDetails(true); return; }
        if (act === "play" || act === "restart") {
            var m = det.item;
            playItem({ kind: "movie", id: m.id, ext: m.ext, name: m.name, icon: m.icon, title: clean(m.name) }, act === "play" ? resumeOf("movie", m.id) : 0);
            return;
        }
        if (act === "next") { var nx = nextEpisode(det.item.id); if (nx) playEpisode(nx.s, nx.i, nx.resume); return; }
        if (el.hasAttribute("data-season")) { det.season = el.getAttribute("data-season"); renderDetails(true); return; }
        if (el.hasAttribute("data-ep")) { var i2 = +el.getAttribute("data-ep"), e = det.seasons[det.season][i2]; playEpisode(det.season, i2, resumeOf("episode", String(e.id))); return; }
        if (el.id === "s-reload") { cat.movies = null; toast("Reloading…"); loadCatalog(function () { toast("Catalogue up to date"); }); return; }
        if (el.id === "s-clear") { hist = []; store("hist", hist); toast("Continue watching cleared"); paintSection(); focus($("s-clear")); return; }
        if (el.id === "s-clearfav") { favs = []; store("favs", favs); toast("My list cleared"); paintSection(); focus($("s-clearfav")); return; }
        if (el.hasAttribute("data-sec")) { var f2 = $("set-main").querySelector(".f"); if (f2) focus(f2); return; }
        if (el.hasAttribute("data-set") || el.hasAttribute("data-toggle")) {
            var sk = el.getAttribute("data-set") || el.getAttribute("data-toggle"), sv = el.getAttribute("data-val");
            settings[sk] = el.hasAttribute("data-toggle") ? !settings[sk] : (sk === "step" ? +sv : sv);
            store("set", settings);
            paintSection();
            focus($("set-main").querySelector(el.hasAttribute("data-toggle") ? '[data-toggle="' + sk + '"]' : '[data-set="' + sk + '"][data-val="' + sv + '"]'));
            return;
        }
        if (el.id === "s-out") { localStorage.removeItem("lumen.acc"); acc = null; cat = { live: null, movies: null, series: null, liveCats: [], movieCats: [], seriesCats: [] }; showLogin(); return; }
    }
    function goBack() {
        if (cur) { closePlayer(); return; }
        if (screenEl === $("details")) { setScreen("main"); selectTab(tab, false); var t = document.querySelector('.card[data-id="' + (det && det.item.id) + '"]'); focus(t || topSel()); return; }
        if (screenEl === $("main")) {
            if (focused && !focused.closest("#topbar")) { focus(topSel()); return; }
            if (tab !== "home") { selectTab("home", false); focus(topSel()); return; }
        }
        try { tizen.application.getCurrentApplication().exit(); } catch (x) { /* ignore */ }
    }
    document.addEventListener("keydown", function (e) {
        var k = e.keyCode;
        // typing in a field: the IME has the keys until Enter / Back closes it
        if (document.activeElement && document.activeElement.tagName === "INPUT") {
            if (k === 13 || k === 65376 || k === 10009 || k === 65385) { document.activeElement.blur(); e.preventDefault(); }
            if (k !== 38 && k !== 40) return;
        }
        if (cur && !$("submenu").classList.contains("hidden")) { menuKey(k); e.preventDefault(); return; }
        if (cur && osdOn() && osdKey(k)) { e.preventDefault(); return; }
        if (cur) {
            switch (k) {
                case 13: osd(true, "play"); break;
                case 10252: pause(st === "playing"); break;
                case 415: pause(false); break;
                case 19: pause(true); break;
                case 413: case 10009: closePlayer(); break;
                case 417: case 39: seek(pos + (+settings.step || 10)); break;
                case 412: case 37: seek(pos - (+settings.step || 10)); break;
                case 427: if (cur.live) zap(-1); break;
                case 428: if (cur.live) zap(1); break;
                case 38: if (cur.live) zap(-1); else osd(true, "bar"); break;
                case 40: if (cur.live) zap(1); else osd(true, "play"); break;
                case 403: case 406: openMenu(); break; // red / blue: subtitles (also on live)
            }
            e.preventDefault();
            return;
        }
        switch (k) {
            case 37: move("left"); break;
            case 38: move("up"); break;
            case 39: move("right"); break;
            case 40: move("down"); break;
            case 13: enter(); break;
            case 10009: goBack(); break;
            default: return;
        }
        e.preventDefault();
    });
    document.addEventListener("visibilitychange", function () { if (document.hidden && st === "playing") pause(true); });
    setInterval(function () { if (st === "playing" || st === "loading") state(); }, 2000);

    // ================================================================ start
    log("app start, avplay=" + !!av + ", signed in=" + !!acc);
    connect();
    if (acc) startApp(); else showLogin();
})();
