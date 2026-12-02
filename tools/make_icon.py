"""Generate assets/ferrotv.ico (and a 512 px PNG) without any third-party library.

The icon: a dark rounded square with a soft top highlight and a white play triangle.
Run: python tools/make_icon.py
"""
import math
import os
import struct
import zlib

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
OUT = os.path.join(ROOT, "assets")


def render(size):
    """RGBA bytes, rows top to bottom, 4x supersampled."""
    ss = 4
    n = size * ss
    r = 0.22 * n  # corner radius
    # play triangle (slightly right of centre so it looks centred)
    cx, cy = 0.53 * n, 0.5 * n
    h = 0.40 * n
    tri = [(cx - h * 0.42, cy - h * 0.5), (cx - h * 0.42, cy + h * 0.5), (cx + h * 0.5, cy)]

    def inside_rr(x, y):
        dx = max(r - x, 0, x - (n - r))
        dy = max(r - y, 0, y - (n - r))
        return dx * dx + dy * dy <= r * r

    def inside_tri(x, y):
        (x1, y1), (x2, y2), (x3, y3) = tri
        d1 = (x - x2) * (y1 - y2) - (x1 - x2) * (y - y2)
        d2 = (x - x3) * (y2 - y3) - (x2 - x3) * (y - y3)
        d3 = (x - x1) * (y3 - y1) - (x3 - x1) * (y - y1)
        neg = d1 < 0 or d2 < 0 or d3 < 0
        pos = d1 > 0 or d2 > 0 or d3 > 0
        return not (neg and pos)

    rows = []
    for py in range(size):
        row = bytearray()
        for px in range(size):
            acc = [0.0, 0.0, 0.0, 0.0]
            for sy in range(ss):
                for sx in range(ss):
                    x, y = px * ss + sx + 0.5, py * ss + sy + 0.5
                    if not inside_rr(x, y):
                        continue
                    t = y / n
                    # background: #1b2130 at the top -> #0b0e14 at the bottom
                    c = [27 + (11 - 27) * t, 33 + (14 - 33) * t, 48 + (20 - 48) * t]
                    if inside_tri(x, y):
                        c = [245, 246, 248]
                    acc[0] += c[0]; acc[1] += c[1]; acc[2] += c[2]; acc[3] += 255
            k = ss * ss
            row += bytes(int(round(v / k)) for v in acc)
        rows.append(bytes(row))
    return rows


def png(size):
    rows = render(size)
    raw = b"".join(b"\x00" + r for r in rows)

    def chunk(tag, data):
        c = struct.pack(">I", len(data)) + tag + data
        return c + struct.pack(">I", zlib.crc32(tag + data) & 0xFFFFFFFF)

    ihdr = struct.pack(">IIBBBBB", size, size, 8, 6, 0, 0, 0)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", ihdr) + chunk(b"IDAT", zlib.compress(raw, 9)) + chunk(b"IEND", b"")


def main():
    os.makedirs(OUT, exist_ok=True)
    sizes = [16, 24, 32, 48, 64, 128, 256]
    images = [png(s) for s in sizes]
    header = struct.pack("<HHH", 0, 1, len(sizes))
    offset = 6 + 16 * len(sizes)
    entries = b""
    for s, data in zip(sizes, images):
        entries += struct.pack("<BBBBHHII", s % 256, s % 256, 0, 0, 1, 32, len(data), offset)
        offset += len(data)
    with open(os.path.join(OUT, "ferrotv.ico"), "wb") as f:
        f.write(header + entries + b"".join(images))
    with open(os.path.join(OUT, "ferrotv-512.png"), "wb") as f:
        f.write(png(512))
    print("wrote assets/ferrotv.ico and assets/ferrotv-512.png")


if __name__ == "__main__":
    main()
