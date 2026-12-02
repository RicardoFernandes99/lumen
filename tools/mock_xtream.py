"""Tiny fake Xtream Codes server for testing FerroTV without a real provider.

Usage:  python tools/mock_xtream.py <video.mp4> [port]
Login in the app with server http://127.0.0.1:8899, username "test", password "test".
Every movie/episode/channel plays the given video file.
"""
import json
import os
import sys
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.parse import parse_qs, urlparse

VIDEO = os.path.abspath(sys.argv[1]) if len(sys.argv) > 1 else None
PORT = int(sys.argv[2]) if len(sys.argv) > 2 else 8899
USER, PASS = "test", "test"

LIVE_CATS = [{"category_id": "1", "category_name": "PT | Notícias"}, {"category_id": "2", "category_name": "EN | Sports"}]
VOD_CATS = [{"category_id": "10", "category_name": "NF | Comedy"}, {"category_id": "11", "category_name": "Drama"}]
SERIES_CATS = [{"category_id": "20", "category_name": "EN | Crime"}]

LIVE = [
    {"stream_id": 101, "name": "PT: Canal Teste HD", "category_id": "1"},
    {"stream_id": 102, "name": "PT: Notícias 24", "category_id": "1"},
    {"stream_id": 201, "name": "EN: Sports One", "category_id": "2"},
]
VOD = [
    {"stream_id": 301, "name": "NF - Johnny English Strikes Again (2018)", "category_id": "10", "container_extension": "mp4", "rating": "6.2"},
    {"stream_id": 302, "name": "Inception (2010)", "category_id": "11", "container_extension": "mp4", "rating": 8.8},
]
VOD_TMDB = {"301": "463272", "302": "27205"}

# Extra filler titles + generated artwork so the poster grid can be tested.
IMG = "http://127.0.0.1:{port}/img/{kind}/{n}.bmp"
for i in range(40):
    VOD.append({"stream_id": 1000 + i, "name": f"Sample Movie {i + 1} ({1990 + i})", "category_id": "11" if i % 3 else "10",
                "container_extension": "mp4", "rating": round(5 + (i * 37 % 45) / 10, 1)})
for i in range(12):
    LIVE.append({"stream_id": 2000 + i, "name": f"PT: Channel {i + 1} HD", "category_id": "1"})
for i in range(14):
    SERIES.append({"series_id": 3000 + i, "name": f"Sample Series {i + 1}", "category_id": "20", "releaseDate": f"{2010 + i}-01-01"})


def make_bmp(w, h, seed, logo=False):
    """Simple 24-bit BMP: diagonal two-colour gradient (poster) or a circle badge (logo)."""
    import struct
    c1 = ((seed * 73) % 200 + 30, (seed * 151) % 200 + 30, (seed * 29) % 200 + 30)
    c2 = (c1[2] // 3, c1[0] // 3, c1[1] // 3)
    row = (w * 3 + 3) & ~3
    data = bytearray()
    for y in range(h - 1, -1, -1):
        line = bytearray()
        for x in range(w):
            if logo:
                dx, dy = x - w / 2, y - h / 2
                inside = dx * dx + dy * dy < (min(w, h) * 0.42) ** 2
                r, g, b = c1 if inside else (255, 255, 255) if abs(dx) < w * 0.3 and abs(dy) < 3 else (0, 0, 0)
                if not inside and not (abs(dx) < w * 0.3 and abs(dy) < 3):
                    r = g = b = 0
            else:
                t = (x / w + y / h) / 2
                r, g, b = (int(c1[k] * (1 - t) + c2[k] * t) for k in range(3))
                if h * 0.70 < y < h * 0.74 and w * 0.12 < x < w * 0.88:
                    r = g = b = 235
            line += bytes((b, g, r))
        data += line + bytes(row - w * 3)
    hdr = b"BM" + struct.pack("<IHHI", 54 + len(data), 0, 0, 54)
    dib = struct.pack("<IiiHHIIiiII", 40, w, h, 1, 24, 0, len(data), 2835, 2835, 0, 0)
    return hdr + dib + bytes(data)
SERIES = [{"series_id": 401, "name": "EN - Dexter: Resurrection (2025) (US)", "category_id": "20", "tmdb": "259909", "releaseDate": "2025-07-11"}]


class H(BaseHTTPRequestHandler):
    def log_message(self, fmt, *args):
        sys.stderr.write("[mock] " + (fmt % args) + "\n")

    def send_json(self, obj):
        body = json.dumps(obj).encode()
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def do_GET(self):
        u = urlparse(self.path)
        q = {k: v[0] for k, v in parse_qs(u.query).items()}
        if u.path == "/player_api.php":
            if q.get("username") != USER or q.get("password") != PASS:
                return self.send_json({"user_info": {"auth": 0}})
            a = q.get("action")
            cat = q.get("category_id")
            pick = lambda rows: [r for r in rows if not cat or r["category_id"] == cat]
            if a is None:
                return self.send_json({"user_info": {"auth": 1, "status": "Active", "exp_date": "1893456000"}, "server_info": {}})
            if a == "get_live_categories":
                return self.send_json(LIVE_CATS)
            if a == "get_vod_categories":
                return self.send_json(VOD_CATS)
            if a == "get_series_categories":
                return self.send_json(SERIES_CATS)
            port = self.server.server_address[1]
            art = lambda rows, key, kind, field: [dict(r, **{field: IMG.format(port=port, kind=kind, n=r[key])}) for r in pick(rows)]
            if a == "get_live_streams":
                return self.send_json(art(LIVE, "stream_id", "logo", "stream_icon"))
            if a == "get_vod_streams":
                return self.send_json(art(VOD, "stream_id", "poster", "stream_icon"))
            if a == "get_series":
                return self.send_json(art(SERIES, "series_id", "poster", "cover"))
            if a == "get_vod_info":
                return self.send_json({"info": {"tmdb_id": VOD_TMDB.get(q.get("vod_id"), "")}})
            if a == "get_series_info":
                eps = {
                    "1": [{"id": "5011", "episode_num": 1, "title": "A Beating Heart", "container_extension": "mp4", "season": 1}],
                    "2": [
                        {"id": "5021", "episode_num": 1, "title": "Risky Business", "container_extension": "mp4", "season": 2},
                        {"id": "5022", "episode_num": 2, "title": "Episode 2", "container_extension": "mp4", "season": 2},
                    ],
                }
                return self.send_json({"info": {"name": "Dexter: Resurrection", "tmdb": "259909"}, "episodes": eps})
            return self.send_json([])
        if u.path.startswith("/img/"):
            _, _, kind, name = u.path.split("/", 3)
            n = int(name.split(".")[0])
            body = make_bmp(160, 120, n, logo=True) if kind == "logo" else make_bmp(200, 300, n)
            self.send_response(200)
            self.send_header("Content-Type", "image/bmp")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            return self.wfile.write(body)
        if u.path.startswith(("/live/", "/movie/", "/series/")) and VIDEO:
            return self.send_file(VIDEO)
        self.send_response(404)
        self.end_headers()

    def send_file(self, path):
        size = os.path.getsize(path)
        start, end = 0, size - 1
        rng = self.headers.get("Range")
        if rng and rng.startswith("bytes="):
            a, _, b = rng[6:].partition("-")
            start = int(a) if a else 0
            end = int(b) if b else size - 1
            self.send_response(206)
            self.send_header("Content-Range", f"bytes {start}-{end}/{size}")
        else:
            self.send_response(200)
        self.send_header("Content-Type", "video/mp4")
        self.send_header("Accept-Ranges", "bytes")
        self.send_header("Content-Length", str(end - start + 1))
        self.end_headers()
        with open(path, "rb") as f:
            f.seek(start)
            left = end - start + 1
            try:
                while left > 0:
                    chunk = f.read(min(1 << 16, left))
                    if not chunk:
                        break
                    self.wfile.write(chunk)
                    left -= len(chunk)
            except (ConnectionResetError, BrokenPipeError, ConnectionAbortedError):
                pass


if __name__ == "__main__":
    print(f"Mock Xtream on http://127.0.0.1:{PORT}  (user {USER} / pass {PASS})")
    ThreadingHTTPServer(("127.0.0.1", PORT), H).serve_forever()
