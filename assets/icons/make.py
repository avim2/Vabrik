#!/usr/bin/env python3
"""Vabrik's own icons as a small font (vabrik-icons.ttf), for a system without Windows' icon font: the same signs at the same numbers (src/ui/theme.rs, ic).

  python3 assets/icons/make.py [--sheet page.html]

Each is drawn with a round pen on a grid of 24, as the phone app draws its own (android/src/theme.rs, icon). Nothing here is taken from another font."""
import base64, math, os, re, struct, sys
HERE = os.path.dirname(os.path.abspath(__file__)); EM = 2048; G = EM / 24; PEN = 1.65
def arc(cx, cy, r, a, b, n=None, ry=None):
    """points from a to b (degrees, clockwise from the right)"""
    n = n or max(3, int(abs(b - a) / 9)); return [(cx + r * math.cos(math.radians(a + (b - a) * i / n)), cy + (ry or r) * math.sin(math.radians(a + (b - a) * i / n))) for i in range(n + 1)]
def box(x0, y0, x1, y1, r): return arc(x1 - r, y0 + r, r, -90, 0, 5) + arc(x1 - r, y1 - r, r, 0, 90, 5) + arc(x0 + r, y1 - r, r, 90, 180, 5) + arc(x0 + r, y0 + r, r, 180, 270, 5)
def ring(cx, cy, r): return arc(cx, cy, r, 0, 360, 44)[:-1]
line = lambda *p: ("line", list(p)); loop = lambda *p: ("loop", list(p)); fill = lambda *p: ("fill", list(p))
dot = lambda x, y, r: fill(*arc(x, y, r, 0, 360, 24)[:-1])
SQUARE = line((9.6, 12.8), (11.6, 14.8), (15.0, 10.8))
ICONS = {
    "ADD": [line((12, 5), (12, 19)), line((5, 12), (19, 12))],
    "MINUS": [line((5, 12), (19, 12))],
    "CLOSE": [line((6.5, 6.5), (17.5, 17.5)), line((17.5, 6.5), (6.5, 17.5))],
    "SETTINGS": [line((3.5, 7.5), (12.7, 7.5)), line((18.3, 7.5), (20.5, 7.5)), loop(*ring(15.5, 7.5, 2.8)), line((3.5, 16.5), (5.7, 16.5)), line((11.3, 16.5), (20.5, 16.5)), loop(*ring(8.5, 16.5, 2.8))],
    "PIN": [line((8.2, 4), (15.8, 4)), line((9.6, 4), (9.6, 10), (6.8, 14), (17.2, 14), (14.4, 10), (14.4, 4)), line((12, 14), (12, 20.5))],
    "UNPIN": [line((8.2, 4), (15.8, 4)), line((9.6, 4), (9.6, 10), (6.8, 14), (17.2, 14), (14.4, 10), (14.4, 4)), line((12, 14), (12, 20.5)), line((4, 4.5), (20, 20.5))],
    "DELETE": [line((4.5, 6.5), (19.5, 6.5)), line((9, 6.5), (9.8, 4), (14.2, 4), (15, 6.5)), line((6.2, 6.5), (7.2, 20), (16.8, 20), (17.8, 6.5)), line((10.4, 10.2), (10.7, 16.4)), line((13.6, 10.2), (13.3, 16.4))],
    "EDIT": [loop((4.5, 19.5), (5.6, 15), (16, 4.6), (19.4, 8), (9, 18.4)), line((13.6, 7), (17, 10.4))],
    "WARNING": [loop((12, 4), (21, 19.8), (3, 19.8)), line((12, 10), (12, 14.4)), dot(12, 17.1, 1.05)],
    "CHECK": [line((5, 12.5), (10, 17.5), (19.5, 7))],
    "SEARCH": [loop(*ring(10.8, 10.8, 6.3)), line((15.5, 15.5), (20.2, 20.2))],
    "DOWN": [line((5.5, 9), (12, 15.5), (18.5, 9))],
    "UP": [line((5.5, 15.2), (12, 8.7), (18.5, 15.2))],
    "RIGHT": [line((9, 5.5), (15.5, 12), (9, 18.5))],
    "LEFT": [line((15, 5.5), (8.5, 12), (15, 18.5))],
    "FOLDER": [loop((3.5, 18.8), (3.5, 5.5), (9.5, 5.5), (11.5, 8), (20.5, 8), (20.5, 18.8))],
    "FOLDER_OPEN": [line((3.8, 18.6), (3.5, 5.5), (9.3, 5.5), (11.3, 8), (18.6, 8), (18.6, 11)), loop((3.8, 18.8), (6.6, 11.2), (21.4, 11.2), (18.6, 18.8))],
    "FIRST": [line((18, 5.5), (11.5, 12), (18, 18.5)), line((6.5, 5.5), (6.5, 18.5))],
    "LAST": [line((6, 5.5), (12.5, 12), (6, 18.5)), line((17.5, 5.5), (17.5, 18.5))],
    "FILE": [loop((6, 3.5), (13.5, 3.5), (18, 8), (18, 20.5), (6, 20.5)), line((13.5, 3.5), (13.5, 8), (18, 8))],
    "MIC": [loop(*box(8.8, 3.2, 15.2, 14.2, 3.1)), line(*arc(12, 11.3, 6.6, 180, 0, 16)), line((12, 17.9), (12, 21))],
    "SPEAKER": [loop((3.8, 9.4), (7.2, 9.4), (11.6, 5.4), (11.6, 18.6), (7.2, 14.6), (3.8, 14.6)), line(*arc(11.6, 12, 4.6, -36, 36, 8)), line(*arc(11.6, 12, 8.4, -40, 40, 12))],
    "SEND": [line((12, 19.5), (12, 5)), line((6, 11), (12, 5), (18, 11))],
    "STOP": [fill(*box(6.3, 6.3, 17.7, 17.7, 2))],
    "PLAY": [loop((7.5, 4.8), (19, 12), (7.5, 19.2))],
    "PAUSE": [line((8.5, 5.5), (8.5, 18.5)), line((15.5, 5.5), (15.5, 18.5))],
    "CLOCK": [loop(*ring(12, 12, 8.5)), line((12, 7), (12, 12.4), (15.8, 14.4))],
    "PC": [loop(*box(3, 4.5, 21, 16, 2)), line((12, 16), (12, 20)), line((8, 20), (16, 20))],
    "PERSON": [loop(*ring(12, 8.4, 3.9)), line(*arc(12, 20, 7.2, 180, 360, 20, 6.0))],
    "CHIP": [loop(*box(6.5, 6.5, 17.5, 17.5, 1.6)), loop(*box(9.8, 9.8, 14.2, 14.2, 0.6))] + [line((x, y0), (x, y1)) for x in (9.2, 14.8) for y0, y1 in ((3.4, 6.5), (17.5, 20.6))] + [line((x0, y), (x1, y)) for y in (9.2, 14.8) for x0, x1 in ((3.4, 6.5), (17.5, 20.6))],
    "PHONE": [loop(*box(7, 3.2, 17, 20.8, 2.2)), line((10.8, 17.8), (13.2, 17.8))],
    "LINK": [line(*arc(8, 12, 4, 90, 270, 14), (10.6, 8)), line((8, 16), (10.6, 16)), line(*arc(16, 12, 4, -90, 90, 14), (13.4, 16)), line((13.4, 8), (16, 8)), line((9, 12), (15, 12))],
    "PEOPLE": [loop(*ring(9, 8.5, 3.3)), line(*arc(9, 19.4, 6, 180, 360, 18, 5.4)), line(*arc(14.6, 8.5, 3.2, -80, 80, 9)), line((17.2, 14.4), (19.8, 15.8), (21, 19))],
    "PLAYBOOK": [loop(*box(3.6, 4.2, 7.6, 19.8, 0.8)), loop(*box(7.6, 4.2, 11.6, 19.8, 0.8)), loop((13.4, 5.6), (16.9, 4.7), (20.6, 18.7), (17.1, 19.6))],
    "LOCK": [loop(*box(5, 10.5, 19, 20, 2)), line((8, 10.5), *arc(12, 7.7, 4, 180, 360, 14), (16, 10.5)), dot(12, 15.2, 1.3)],
    "CLOUD": [loop(*arc(7.3, 14.4, 4, 90, 232, 14), *arc(12.2, 10.6, 4.9, 200, 345, 14), *arc(17.2, 14.7, 3.7, -68, 90, 14))],
    "COPY": [loop(*box(8.5, 8.5, 19.5, 20, 2)), line((15.5, 5.8), (15, 4.4), (13.8, 4), (6.4, 4), (5, 4.6), (4.5, 6), (4.5, 14), (5, 15.3), (6, 15.8))],
    "REFRESH": [line(*arc(12, 12, 7.7, -30, 245, 28)), line((19.6, 3.9), (18.9, 8.4), (14.4, 7.7))],
    "MORE": [dot(5.8, 12, 1.65), dot(12, 12, 1.65), dot(18.2, 12, 1.65)],
    "CHAT": [loop(*arc(18, 7, 2.5, -90, 0, 5), *arc(18, 14, 2.5, 0, 90, 5), (11.5, 16.5), (7.5, 20.4), (7.5, 16.5), *arc(6, 14, 2.5, 90, 180, 5), *arc(6, 7, 2.5, 180, 270, 5))],
    "FLAG": [line((5.5, 21), (5.5, 4)), line((5.5, 4.5), (19, 4.5), (15.5, 9), (19, 13.5), (5.5, 13.5))],
    "INFO": [loop(*ring(12, 12, 8.5)), line((12, 11.2), (12, 16.4)), dot(12, 8, 1.1)],
    "IDEA": [line((9.4, 17), (9.4, 15.6), *arc(12, 9.6, 6, 128, 412, 26), (14.6, 15.6), (14.6, 17)), line((9.6, 19), (14.4, 19)), line((10.8, 21.2), (13.2, 21.2))],
    "CODE": [line((7.6, 6.8), (2.6, 12), (7.6, 17.2)), line((16.4, 6.8), (21.4, 12), (16.4, 17.2)), line((13.6, 5.2), (10.4, 18.8))],
    "TERMINAL": [loop(*box(3, 4.5, 21, 19.5, 2.2)), line((7, 9), (10.2, 12), (7, 15)), line((12.4, 15), (16.8, 15))],
    "CHECKLIST": [line((3.4, 6.2), (5.1, 7.9), (8, 4.4)), line((11.5, 6.2), (20.6, 6.2)), line((3.4, 12.6), (5.1, 14.3), (8, 10.8)), line((11.5, 12.6), (20.6, 12.6)), line((4, 18.8), (7.6, 18.8)), line((11.5, 18.8), (20.6, 18.8))],
    "CLONE": [line((12, 4), (12, 15.4)), line((6.6, 10), (12, 15.4), (17.4, 10)), line((5, 20), (19, 20))],
    "ARCHIVE": [loop(*box(3.5, 4.5, 20.5, 9, 1.2)), line((5, 9), (5, 19.5), (19, 19.5), (19, 9)), line((9.5, 13), (14.5, 13))],
    "TOOL": [loop(*arc(15.8, 8.2, 4.9, 20, -46, 7), (15.9, 7.0), (17, 8.1), *arc(15.8, 8.2, 4.9, -2, 0, 3)) if False else line(*arc(15.6, 8.4, 4.8, -62, -208, 14), (4.2, 17), (7, 19.8), *arc(15.6, 8.4, 4.8, 118, -28, 14), (16.6, 9.6), (14.4, 7.4), (17.85, 4.16))],
    "LOOK": [line((14.2, 20.2), *arc(12, 12, 8.6, 76, 360, 32), (20.4, 13.4), (19, 14.6), (15.6, 14.6), (14.2, 15.6), (13.9, 17.2), (14.8, 18.6), (14.2, 20.2)), dot(8.2, 9.4, 1.2), dot(12.4, 7.2, 1.2), dot(16.4, 9.6, 1.2), dot(7.4, 13.9, 1.2)],
    "BLOCKED": [loop(*ring(12, 12, 8.5)), line((6.1, 6.1), (17.9, 17.9))],
    "PICTURE": [loop(*box(3.5, 4.5, 20.5, 19.5, 2.6)), loop(*ring(8.8, 9.6, 1.6)), line((4.5, 17.5), (10, 12.8), (13, 15.4), (15.8, 12.4), (20, 16.4))],
    "MENU": [line((4, 6.5), (20, 6.5)), line((4, 12), (20, 12)), line((4, 17.5), (20, 17.5))],
    "FILTER": [loop((3.8, 5), (20.2, 5), (14, 12.6), (14, 18.6), (10, 20.4), (10, 12.6))],
    "BACK": [line((8.6, 4.6), (4.2, 9), (8.6, 13.4)), line((4.2, 9), *arc(14.2, 14.2, 5.2, -90, 90, 14), (8, 19.4))],
}

def area(c): return sum(a[0] * b[1] - b[0] * a[1] for a, b in zip(c, c[1:] + c[:1])) / 2
def side(p, closed, w):
    """the line beside the path p, at w to its left (or right: w below 0); outside of a sharp bend it goes round it"""
    p = [q for i, q in enumerate(p) if i == 0 or math.dist(q, p[i - 1]) > 1e-3]
    if closed and math.dist(p[0], p[-1]) < 1e-3: p.pop()
    n = len(p); out = []; u = lambda a, b: ((b[0] - a[0]) / math.dist(a, b), (b[1] - a[1]) / math.dist(a, b)); left = lambda d: (d[1], -d[0])
    for i, q in enumerate(p):
        a = left(u(p[i - 1], q)) if closed or i else None; b = left(u(q, p[(i + 1) % n])) if closed or i < n - 1 else None
        a, b = a or b, b or a; c = a[0] * b[0] + a[1] * b[1]; turn = a[0] * b[1] - a[1] * b[0]
        if c > 0.9 or turn * w < 0:           # nearly straight, or the inner side of a bend: where the two lines meet
            k = w / max(1 + c, 0.25); out.append((q[0] + (a[0] + b[0]) * k, q[1] + (a[1] + b[1]) * k))
        else:
            t = math.atan2(turn, c); m = max(2, int(abs(t) / 0.35))
            for j in range(m + 1): s = t * j / m; out.append((q[0] + (a[0] * math.cos(s) - a[1] * math.sin(s)) * w, q[1] + (a[0] * math.sin(s) + a[1] * math.cos(s)) * w))
    return out
def cap(q, d, w):
    a = math.atan2(d[1], d[0]); return [(q[0] + w * math.cos(a - math.pi / 2 + math.pi * i / 8), q[1] + w * math.sin(a - math.pi / 2 + math.pi * i / 8)) for i in range(1, 8)]
def outlines(shapes):
    """every outer line runs one way and every hole the other, so that shapes may lie over each other"""
    out = []; w = PEN / 2
    for kind, p in shapes:
        if kind == "fill": out.append(p if area(p) > 0 else p[::-1]); continue
        a, b = side(p, kind == "loop", w), side(p, kind == "loop", -w)
        if kind == "loop":
            if abs(area(a)) < abs(area(b)): a, b = b, a
            out += [a if area(a) > 0 else a[::-1], b if area(b) < 0 else b[::-1]]
        else:
            d = lambda x, y: ((y[0] - x[0]) / math.dist(x, y), (y[1] - x[1]) / math.dist(x, y))
            c = a + cap(p[-1], d(p[-2], p[-1]), w) + b[::-1] + cap(p[0], d(p[1], p[0]), w); out.append(c if area(c) > 0 else c[::-1])
    return out

def glyph(cs):
    """(y goes up in a font: that turns the way round a line runs, as TrueType wants it)"""
    cs = [[(round(x * G), round(EM - y * G)) for x, y in c] for c in cs]; cs = [[q for i, q in enumerate(c) if q != c[i - 1]] for c in cs]; pts = [q for c in cs for q in c]
    xs, ys = [p[0] for p in pts], [p[1] for p in pts]; b = struct.pack(">h4h", len(cs), min(xs), min(ys), max(xs), max(ys)); e = -1
    for c in cs: e += len(c); b += struct.pack(">H", e)
    b += struct.pack(">H", 0); fl, dx, dy = b"", b"", b""; px = py = 0
    for x, y in pts:
        f = 1
        for v, short, same in ((x - px, 2, 16), (y - py, 4, 32)):
            t = b""
            if v == 0: f |= same
            elif -256 < v < 256: f |= short | (same if v > 0 else 0); t = bytes([abs(v)])
            else: t = struct.pack(">h", v)
            if short == 2: dx += t
            else: dy += t
        fl += bytes([f]); px, py = x, y
    b += fl + dx + dy; return b + b"\0" * (-len(b) % 4), (min(xs), min(ys), max(xs), max(ys)), len(pts), len(cs)
def font(codes):
    names = sorted(ICONS, key=lambda n: codes[n]); gl = [(b"", (0, 0, 0, 0), 0, 0)] + [glyph(outlines(ICONS[n])) for n in names]; loca, body = [0], b""
    for g in gl: body += g[0]; loca.append(len(body))
    n = len(gl); box_ = [f(g[1][i] for g in gl[1:]) for i, f in enumerate((min, min, max, max))]; t = {}
    seg = [(codes[x], i + 1) for i, x in enumerate(names)] + [(0xFFFF, 0)]; k = len(seg); r = 2 * (1 << int(math.log2(k)))
    sub = struct.pack(">HHHHHHH", 4, 16 + 8 * k, 0, 2 * k, r, int(math.log2(r / 2)), 2 * k - r) + b"".join(struct.pack(">H", c) for c, _ in seg) + b"\0\0" + b"".join(struct.pack(">H", c) for c, _ in seg) \
        + b"".join(struct.pack(">H", (i - c) & 0xFFFF if c != 0xFFFF else 1) for c, i in seg) + b"\0\0" * k
    t["cmap"] = struct.pack(">HHHHI", 0, 1, 3, 1, 12) + sub; t["glyf"] = body; t["loca"] = b"".join(struct.pack(">I", x) for x in loca)
    t["head"] = struct.pack(">IIIIHHqq4hHHhhh", 0x10000, 0x10000, 0, 0x5F0F3CF5, 3, EM, 3849984000, 3849984000, *box_, 0, 8, 2, 1, 0)
    t["hhea"] = struct.pack(">IhhhHhhhhhhhhhhhH", 0x10000, EM, 0, 0, EM, box_[0], EM - box_[2], box_[2], 1, 0, 0, 0, 0, 0, 0, 0, n); t["hmtx"] = b"".join(struct.pack(">Hh", EM, g[1][0]) for g in gl)
    t["maxp"] = struct.pack(">IHHHHHHHHHHHHHH", 0x10000, n, max(g[2] for g in gl), max(g[3] for g in gl), 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0)
    words = [(1, "Vabrik Icons"), (2, "Regular"), (3, "Vabrik Icons 1"), (4, "Vabrik Icons"), (5, "Version 1.0"), (6, "VabrikIcons-Regular"), (13, "Apache License 2.0")]; s = b""; rec = b""
    for i, w in words: w = w.encode("utf-16-be"); rec += struct.pack(">HHHHHH", 3, 1, 0x409, i, len(w), len(s)); s += w
    t["name"] = struct.pack(">HHH", 0, len(words), 6 + len(rec)) + rec + s; t["post"] = struct.pack(">IIhhIIIII", 0x30000, 0, -100, 50, 0, 0, 0, 0, 0)
    t["OS/2"] = struct.pack(">HhHHH", 4, EM, 400, 5, 0) + struct.pack(">11h", *[0] * 11) + b"\0" * 10 + struct.pack(">4I", 0, 0, 0, 0) + b"VABK" + struct.pack(">HHHhhhHHIIhhHHH", 64, min(codes[x] for x in names), max(codes[x] for x in names), EM, 0, 0, EM, 0, 1, 0, 1000, 1400, 0, 32, 1)
    tags = sorted(t); at = 12 + 16 * len(tags); head, data = b"", b""; pad = lambda b: b + b"\0" * (-len(b) % 4); add = lambda b: sum(struct.unpack(">%dI" % (len(pad(b)) // 4), pad(b))) & 0xFFFFFFFF
    for g in tags: head += g.encode() + struct.pack(">III", add(t[g]), at + len(data), len(t[g])); data += pad(t[g])
    p = 1 << int(math.log2(len(tags))); f = struct.pack(">IHHHH", 0x10000, len(tags), p * 16, int(math.log2(p)), len(tags) * 16 - p * 16) + head + data
    o = at + sum(len(pad(t[g])) for g in tags[:tags.index("head")]) + 8; return f[:o] + struct.pack(">I", (0xB1B0AFBA - add(f)) & 0xFFFFFFFF) + f[o + 4:]
def main():
    src = open(os.path.join(HERE, "..", "..", "src", "ui", "theme.rs"), encoding="utf-8").read(); codes = {m[1]: int(m[2], 16) for m in re.finditer(r"pub const ([A-Z_]+): char = '\\u\{([0-9A-F]+)\}';", src)}
    if set(codes) != set(ICONS): sys.exit("not the same signs as in theme.rs: " + ", ".join(sorted(set(codes) ^ set(ICONS))))
    f = font(codes); open(os.path.join(HERE, "vabrik-icons.ttf"), "wb").write(f); print("%d signs, %d bytes" % (len(ICONS), len(f)))
    if "--sheet" in sys.argv:
        cell = "".join('<div><i>&#x%X;</i><i class=s>&#x%X;</i><i class="s w">&#x%X;</i><b>%s</b></div>' % (codes[n], codes[n], codes[n], n) for n in sorted(ICONS))
        page = '<style>@font-face{font-family:V;src:url(data:font/ttf;base64,%s)}body{background:#101418;color:#e8e8e4;font:11px sans-serif;display:grid;grid-template-columns:repeat(10,1fr);gap:8px;margin:12px}i{font:44px V;margin-right:8px}i.s{font-size:17px}i.w{font-family:"Segoe Fluent Icons"}b{display:block;font-weight:400;color:#889}</style>' % base64.b64encode(f).decode()
        open(sys.argv[sys.argv.index("--sheet") + 1], "w", encoding="utf-8").write("<!doctype html><meta charset=utf-8>" + page + cell)
if __name__ == "__main__": main()
