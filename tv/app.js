// Lumen for Samsung TV (Tizen). A full app driven by the TV remote (sign in, Home, Live TV,
// Movies, Series, Search, details, player) and a cast target for the phone, like YouTube's TV app:
// the phone finds the TV, launches this app through the TV's multiscreen service (port 8001) and
// talks to it on the channel CHANNEL; the TV fetches and plays the stream itself with AVPlay.
//
// Phone -> TV (event "lumen", data = JSON):
//   {cmd:"login", server, username, password}   the TV keeps the account (first start)
//   {cmd:"play", url, title, sub, start (s), live (bool), id}
//   {cmd:"pause"} {cmd:"resume"} {cmd:"toggle"} {cmd:"seek", t (s)} {cmd:"seekby", d (s)}
//   {cmd:"stop"} {cmd:"audio", index} {cmd:"subs", index (-1 = off)} {cmd:"hello", name} {cmd:"state"}
// TV -> phone (event "state", broadcast, data = JSON):
//   {state:"idle"|"loading"|"playing"|"paused"|"ended"|"error", pos, dur, title, sub, id, live,
//    audio:[{index,label}], subs:[{index,label}], error}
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
        $("osd-hint").textContent = cur.live ? "Up / down: change channel   ·   Back: leave" : "Left / right: skip   ·   OK: pause   ·   Back: leave";
    }
    function osd(on) {
        show("osd", on && !!cur);
        clearTimeout(osdTimer);
        if (on && st === "playing") osdTimer = setTimeout(function () { show("osd", false); }, 4000);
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
                    pos = ms / 1000; paint();
                    if (Date.now() - lastSave > 20000) { lastSave = Date.now(); saveProgress(); }
                },
                onstreamcompleted: function () {
                    st = "ended"; state();
                    if (cur && cur.h) { cur.h.pos = dur; cur.h.dur = dur; record(cur.h); }
                    if (settings.autoplay && cur && cur.h && cur.h.kind === "episode" && det && det.seasons) { var nx = nextEpisode(cur.h.series_id); closePlayer(); if (nx && nx.resume === 0) { toast("Next episode"); playEpisode(nx.s, nx.i, 0); } return; }
                    closePlayer();
                },
                onerror: function (e) { st = "error"; show("spin", false); toast("Can't play this: " + e); log("error " + e); state(String(e)); }
            });
            log("prepare");
            av.prepareAsync(function () {
                log("prepared, duration " + av.getDuration());
                dur = (av.getDuration() || 0) / 1000;
                show("idle", false);
                var go = function () { av.play(); st = "playing"; show("spin", false); paint(); osd(true); state(); };
                if (!cur.live && start > 5 && dur > 0) av.seekTo(Math.floor(start * 1000), go, go); else go();
            }, function (e) { st = "error"; show("spin", false); toast("Can't open this stream"); log("prepare error " + e); state(String(e)); });
        } catch (e) {
            st = "error"; show("spin", false); toast("Can't play this"); state(String(e));
        }
    }
    function seek(t) {
        if (!cur || cur.live || !(dur > 0)) return;
        t = Math.max(0, Math.min(dur - 2, t));
        pos = t; paint(); osd(true);
        try { av.seekTo(Math.floor(t * 1000), function () { state(); }, function () { /* ignore */ }); } catch (e) { /* not ready */ }
    }
    function pause(on) {
        if (!cur) return;
        try { if (on) { av.pause(); st = "paused"; } else { av.play(); st = "playing"; } } catch (e) { return; }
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

    // ================================================================ cast channel (phone)
    var ws = null, retry = 0;
    function send(event, data) {
        if (ws && ws.readyState === 1) ws.send(JSON.stringify({ method: "ms.channel.emit", params: { event: event, data: JSON.stringify(data), to: "broadcast" } }));
    }
    function tracks(kind) {
        var out = [];
        try {
            var all = av.getTotalTrackInfo();
            for (var i = 0; i < all.length; i++) {
                if (all[i].type !== kind) continue;
                var label = "";
                try { var x = JSON.parse(all[i].extra_info); label = x.language || x.track_lang || ""; } catch (e) { /* not JSON */ }
                out.push({ index: all[i].index, label: label || (kind === "AUDIO" ? "Audio " : "Subtitle ") + (out.length + 1) });
            }
        } catch (e) { /* no stream yet */ }
        return out;
    }
    function state(err) {
        var playing = st === "playing" || st === "paused";
        send("state", {
            state: st, pos: pos, dur: dur, error: err || "",
            title: cur ? cur.title : "", sub: cur ? cur.sub : "", id: cur ? cur.id : "", live: cur ? !!cur.live : false,
            audio: playing ? tracks("AUDIO") : [], subs: playing ? tracks("TEXT") : []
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
            case "subs":
                try { if (d.index < 0) av.setSilentSubtitle(true); else { av.setSilentSubtitle(false); av.setSelectTrack("TEXT", d.index); } } catch (e) { /* ignore */ }
                state();
                break;
            case "state": state(); break;
        }
    }

    // ================================================================ remote keys
    var KEYS = ["MediaPlayPause", "MediaPlay", "MediaPause", "MediaStop", "MediaFastForward", "MediaRewind", "ChannelUp", "ChannelDown"];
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
        if (cur) {
            switch (k) {
                case 10252: case 13: pause(st === "playing"); break;
                case 415: pause(false); break;
                case 19: pause(true); break;
                case 413: case 10009: closePlayer(); break;
                case 417: case 39: seek(pos + (+settings.step || 10)); break;
                case 412: case 37: seek(pos - (+settings.step || 10)); break;
                case 427: case 38: if (cur.live) zap(-1); else osd(true); break;
                case 428: case 40: if (cur.live) zap(1); else osd(true); break;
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
