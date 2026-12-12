"""Hand pixel edits: out/sneak-v3-b.native.png -> out/sneak-v3-b2.native.png. Every colour is an Apollo entry.
usage: uv run touchup_sneak_v3_b2.py && uv run banner.py out/sneak-v3-b2.native.png ../../sneak/sneak-peek-v3-b2.png
"""
import numpy as np
from PIL import Image
PX = str(__import__("pathlib").Path(__file__).resolve().parent) + "/"
pal = {h: tuple(int(h[i:i+2], 16) for i in (0, 2, 4)) for h in open(PX + "apollo.hex").read().split()}
a = np.array(Image.open(PX + "out/sneak-v3-b.native.png").convert("RGB"))
C = lambda h: np.array(pal[h], np.uint8)
hx = lambda y, x: "%02x%02x%02x" % tuple(a[y, x])

def line(p, q):
    (x0, y0), (x1, y1) = p, q
    n = max(abs(x1 - x0), abs(y1 - y0))
    return [(round(x0 + (x1 - x0) * t / n), round(y0 + (y1 - y0) * t / n)) for t in range(n + 1)]

def path(pts):
    out = []
    for p, q in zip(pts, pts[1:]):
        for c in line(p, q):
            if not out or out[-1] != c: out.append(c)
    return out

def inpaint(mask, rowbias=True):
    """Fill masked pixels from the most common unmasked colour nearby (same row first: bell bands are horizontal)."""
    m = mask.copy()
    while m.any():
        for y, x in np.argwhere(m):
            cand = []
            for r in ((0,) if rowbias else ()) + (1, 2):
                for dy in range(-r, r + 1):
                    for dx in range(-3, 4):
                        yy, xx = y + dy, x + dx
                        if (dy or dx) and 0 <= yy < a.shape[0] and 0 <= xx < a.shape[1] and not m[yy, xx]:
                            cand.append(hx(yy, xx))
                if len(cand) >= 3: break
            if cand:
                a[y, x] = C(max(sorted(set(cand)), key=cand.count)); m[y, x] = False

# ---------------------------------------------------------------- 1. bell crack
DARK = {"090a14", "10141f", "151d28", "172038", "241527", "341c27", "202e37", "411d31"}
old = path([(389, 19), (392, 30), (395, 37), (397, 40), (401, 37), (405, 34), (410, 29)]) + \
      path([(397, 40), (392, 47), (389, 52), (387, 56), (383, 60), (380, 63), (377, 67), (376, 71), (376, 75)])
mask = np.zeros(a.shape[:2], bool)
for x, y in old:
    for dy in range(-2, 3):
        for dx in range(-2, 3):
            if dx * dx + dy * dy <= 5 and hx(y + dy, x + dx) in DARK and not (57 <= y + dy <= 59 or y + dy >= 73):
                mask[y + dy, x + dx] = True
mask[30:45, 396:411] |= np.isin(np.array([[hx(y, x) for x in range(396, 411)] for y in range(30, 45)]), list(DARK))
inpaint(mask)

BRIGHT = {"de9e41", "e8c170", "da863e", "d0da91", "ebede9", "e7d5b3", "d7b594"}
def crack(pts, widths, core, hi, side):
    """pts: polyline; widths/core per point index fraction; hi: highlight colour fn; side: (dx,dy) of highlight edge."""
    cells = path(pts)
    n = len(cells)
    for i, (x, y) in enumerate(cells):
        t = i / (n - 1)
        if t > 0.9 and i % 2: continue  # broken, dotted tip
        a[y, x] = C(core(t))
        if widths(t) > 1: a[y, x - 1] = C("090a14")
    for i, (x, y) in enumerate(cells):
        t = i / (n - 1)
        if t > 0.85: continue
        hx_, hy_ = x + side[0], y + side[1]
        if (hx_, hy_) in cells: continue
        bg = hx(hy_, hx_)
        if bg in BRIGHT or bg in {"be772b", "ad7757", "884b2b"}:
            a[hy_, hx_] = C("ebede9" if bg in {"e8c170", "d0da91", "ebede9"} else "e8c170" if bg in BRIGHT else "de9e41")

core = lambda t: "090a14" if t < 0.35 else "151d28" if t < 0.65 else "341c27" if t < 0.85 else "7a4841"
main = [(377, 76), (378, 72), (378, 69), (380, 66), (382, 62), (383, 59), (383, 56), (385, 53), (387, 49),
        (387, 46), (389, 42), (390, 38), (390, 34), (391, 31), (391, 27), (392, 24)]
crack(main, lambda t: 2 if t < 0.2 else 1, core, None, (1, 0))
branch = [(387, 46), (390, 45), (393, 44), (395, 42), (398, 41), (401, 40)]
crack(branch, lambda t: 1, lambda t: "151d28" if t < 0.5 else "341c27" if t < 0.8 else "7a4841", None, (0, 1))
# chip in the lip where the crack exits
for x, y in [(376, 77), (377, 77), (377, 78)]: a[y, x] = C("090a14")

Image.fromarray(a).save(PX + "out/sneak-v3-b2.native.png")

# ---------------------------------------------------------------- 2. faces
LEG = {"L": "e7d5b3", "K": "d7b594", "M": "c09473", "S": "ad7757", "D": "7a4841", "O": "341c27", "E": "241527",
       "h": "e7d5b3", "H": "ebede9", "g": "d7b594", "Y": "de9e41", "T": "73bed3", "I": "4f8fba", "B": "ad7757", "Q": "884b2b",
       "W": "ebede9"}
def stamp(a, C, x0, y0, rows, leg, bgdx=3):
    """'.' keeps the pixel, 'z' copies the background bgdx px outward (to tidy the silhouette)."""
    src = a.copy()
    for j, r in enumerate(rows):
        for i, ch in enumerate(r.split()):
            y, x = y0 + j, x0 + i
            if ch == "z": a[y, x] = src[y, x + bgdx]
            elif ch != ".": a[y, x] = C(leg[ch])

SERA = (244, 169, [
    ". h h H H h h . .",
    ". h h h h h g g z",
    ". g Y Y Y Y Y T z",
    ". g g K L L L z z",
    ". g M K K L L L z",
    ". g M K B B L L z",
    ". g M K E E K L z",
    ". g S K K I K L L",
    ". g S M K K K L L",
    ". g S M K K K L z",
    ". g D S M K K D z",
    ". g D S M K Q L z",
    ". . D S M K K L z",
    ". . D D S M K z z",
    ". . . D D S . . .",
    ". . . . D S . . ."], dict(LEG, B="ad7757", I="4f8fba"), 3)
KORR = (476, 170, [
    "z z . . Y R R R R",
    "z z . Y R R R R R",
    "z z Y R R R R R R",
    "z z L K K M R R R",
    "z z L K K M M R R",
    "z z B B B M D R R",
    "z z K E M M D R R",
    "z L K K M M D R R",
    "z L K M M M D R R",
    "z z D K M N D R R",
    "z z N N N N N V R",
    "z z N O N N V V V",
    "z z N N N V V V V",
    "z z . N N V V V .",
    "z z . . N V V . ."], dict(LEG, R="884b2b", B="4d2b32", E="241527", K="d7b594", M="c09473", D="ad7757",
                            N="884b2b", V="602c2c", O="341c27", Y="de9e41", L="e8c170"), -3)
QUILL = (309, 223, [
    "P P P P V . .",
    "P P P V V P .",
    "P S K K L P .",
    "P S K K E E .",
    "P S K K I L .",
    "P S K K K L K",
    "P S S K K K .",
    "P D S K Q K .",
    "C D S K K . .",
    "C C D S . . .",
    "C C C D . . ."], dict(LEG, P="402751", V="7a367b", I="7a367b", C="241527"), 3)

for x0, y0, rows, leg, bg in (SERA, KORR, QUILL):
    stamp(a, C, x0, y0, rows, leg, bg)
Image.fromarray(a).save(PX + "out/sneak-v3-b2.native.png")

# ---------------------------------------------------------------- 3. card on the altar
TL, TR, BR, BL = (367, 132), (421, 121), (419, 200), (361, 207)
P = lambda u, v: (TL[0] + (TR[0] - TL[0]) * u + (BL[0] - TL[0]) * v + (TL[0] - TR[0] + BR[0] - BL[0]) * u * v,
                  TL[1] + (TR[1] - TL[1]) * u + (BL[1] - TL[1]) * v + (TL[1] - TR[1] + BR[1] - BL[1]) * u * v)
grid = lambda: ((u / 300, v / 300) for v in range(301) for u in range(301))
put = lambda x, y, h: a.__setitem__((round(y), round(x)), C(h))
rng = np.random.default_rng(11)

# portrait density: majority filter over the card interior merges the generator's 1-2 px linework into scene-size clusters
cells = {(round(P(u, v)[1]), round(P(u, v)[0])) for u, v in grid() if .06 < u < .94 and .05 < v < .8}
src = a.copy()
code = lambda y, x: tuple(src[y, x])
for _pass in range(2):
  src = a.copy()
  for y, x in cells:
    w = [code(y + dy, x + dx) for dy in (-1, 0, 1) for dx in (-1, 0, 1)]
    best = max(sorted(set(w)), key=w.count)
    if w.count(best) >= 5 and w.count(code(y, x)) <= 2: a[y, x] = best

# ragged lower edge: the card is only partly materialised
cols = 60
end = 0.83 + 0.07 * np.convolve(rng.normal(0, 1, cols + 2), np.ones(3) / 3, "valid")  # smooth per-column edge
vend = lambda u: end[min(int(u * cols), cols - 1)]
cx = lambda y: P(.5, (y - TL[1]) / (BL[1] - TL[1]))[0]
def glow(x, y):
    d = abs(x - cx(y))
    return "ebede9" if d < 1.5 else "e8c170" if d < 4 else "de9e41" if d < 8 else "be772b" if d < 13 else "884b2b" if d < 19 else None
for u, v in grid():
    if v > vend(u):
        x, y = P(u, v); g = glow(x, y)
        if g: put(x, y, g)
        else: a[round(y), round(x)] = a[round(y), round(x) + (-6 if u < .5 else 6)]  # card gone: show what is behind it
# frame: dark outline, gold edge, pale inner line; breaks up as it nears the ragged edge
for i in range(601):
    t = i / 600
    for (u, v, nx, ny) in ((t, 0, 0, -1), (0, t, -1, 0), (1, t, 1, 0)):
        if v > vend(u) - 0.02: continue
        if v > vend(u) - 0.15 and rng.random() < (v - vend(u) + 0.15) * 5: continue
        x, y = P(u, v)
        put(x + nx, y + ny, "341c27"); put(x, y, "de9e41"); put(x - nx, y - ny, "e8c170")
# the edge itself burns in: a broken bright seam along it
for i in range(cols):
    u = (i + .5) / cols; x, y = P(u, vend(u))
    if rng.random() < .75: put(x, y, "ebede9" if abs(x - cx(y)) < 8 else "e8c170")
# rising motes: palette-stepped by distance below the edge, bright head with a dimmer tail
STEP = ["ebede9", "e8c170", "de9e41", "be772b"]
taken = set()
for k in range(400):
    if len(taken) >= 34: break
    u = rng.uniform(.03, .97); dist = rng.random() ** 1.3 * 16
    x, y = P(u, vend(u)); x, y = round(x + rng.normal(0, 1.5)), round(y + 1.5 + dist)
    if any((x + dx, y + dy) in taken for dx in range(-2, 3) for dy in range(-2, 3)) or y > 214: continue
    taken.add((x, y)); lvl = min(int(dist / 4.5), 3)
    put(x, y, STEP[lvl])
    if lvl < 3 and rng.random() < .5: put(x, y + 1, STEP[lvl + 1])

# ---------------------------------------------------------------- 5. clear the type: shift the scene right so the
# tagline no longer touches Quill's cape; the uncovered strip is the mirrored dark left pillar (under the scrim)
SH = 16
a = np.concatenate([a[:, :SH][:, ::-1], a[:, :-SH]], 1)
# trim the trailing tip of Quill's cape so the headline has clear air around it (post-shift coordinates)
CAPE = {"090a14", "10141f", "151d28", "241527", "341c27", "411d31", "402751", "7a367b", "a23e8c", "1e1d39", "4d2b32",
        "e8c170", "de9e41", "da863e", "cf573c", "be772b"}
ly = lambda x: 313 + (x - 238) * 15 / 26  # new hem: (238,313) -> (264,328)
m = np.zeros(a.shape[:2], bool)
for y in range(306, 332):
    for x in range(218, 268):
        if y > ly(x) + 0.5 and hx(y, x) in CAPE and not (y >= 328 and x > 250): m[y, x] = True
# only take what is connected to the cape tail, not dark floor cracks: restrict to the old tail's hull
for y in range(306, 332):
    for x in range(218, 268):
        if m[y, x] and x < 224: m[y, x] = False
inpaint(m)
DARKER = {"c09473": "ad7757", "ad7757": "7a4841", "884b2b": "602c2c", "be772b": "884b2b", "7a4841": "4d2b32"}
for y, x in np.argwhere(m):  # the uncovered stone sits in the cape's shadow
    if hx(y, x) in DARKER: a[y, x] = C(DARKER[hx(y, x)])
for x, y in path([(238, 313), (264, 328)]):
    a[y + 1, x] = C("090a14"); a[y, x] = C("7a367b")

# ---------------------------------------------------------------- 4. figures: tidy wobbly clusters, 1px dark outline
import sys; sys.path.insert(0, PX)
from pixel import cleanup, oklab
plist = [h for h in open(PX + "apollo.hex").read().split()]
parr = np.array([pal[h] for h in plist], np.uint8)
FACES = [(244 + 16, 169, 9, 16), (476 + 16, 170, 9, 15), (309 + 16, 223, 7, 11)]  # x, y, w, h (post-shift)
def tidy(x0, y0, x1, y1):
    sub = a[y0:y1, x0:x1]
    idx = np.array([[plist.index(hx(y, x)) for x in range(x0, x1)] for y in range(y0, y1)])
    m = np.ones(idx.shape, bool)
    for fx, fy, fw, fh in FACES:
        m[max(fy - y0, 0):max(fy + fh - y0, 0), max(fx - x0, 0):max(fx + fw - x0, 0)] = False
    a[y0:y1, x0:x1] = parr[cleanup(idx, oklab(parr), m, tol=0.2, passes=2)]
for box in [(452, 168, 572, 350), (236, 205, 410, 330), (240, 160, 320, 292)]:  # Korrath, Quill, Seravine
    tidy(*box)

BG = {"253a5e", "3c5e8b", "4f8fba", "73bed3", "172038", "1e1d39", "202e37", "394a50", "151d28", "10141f", "090a14"}
WARM = {"ad7757", "c09473", "d7b594", "e7d5b3", "7a4841", "884b2b", "602c2c", "4d2b32", "be772b", "de9e41", "e8c170",
        "a8ca58", "75a743", "468232", "25562e", "ebede9", "d0da91", "341c27", "402751", "7a367b", "a23e8c", "241527"}
from PIL import ImageDraw
def region(poly):
    im = Image.new("1", (a.shape[1], a.shape[0])); ImageDraw.Draw(im).polygon(poly, fill=1); return np.array(im)
def outline(poly):
    """1px outline on background pixels that touch a figure pixel, inside a hand-drawn region polygon."""
    r = region(poly); src = a.copy(); hs = lambda y, x: "%02x%02x%02x" % tuple(src[y, x])
    for y, x in np.argwhere(r):
        if hs(y, x) in BG and hs(y, x) != "090a14" and any(hs(y + dy, x + dx) in WARM for dy, dx in ((0, 1), (0, -1), (1, 0), (-1, 0))):
            a[y, x] = C("10141f")
# Korrath: head, shoulders, shield top and right edge against the blue glass and pillars
outline([(488, 166), (520, 166), (548, 196), (572, 206), (572, 262), (560, 262), (560, 215), (536, 200), (516, 186), (512, 192), (490, 192)])
# Korrath: left arm and pauldron against the grey pillar
outline([(452, 186), (492, 186), (492, 194), (472, 196), (466, 214), (458, 262), (452, 262)])
# Quill: hood, head and back against the grey wall
outline([(309, 204), (333, 204), (334, 224), (334, 242), (296, 242), (300, 230), (308, 220)])
Image.fromarray(a).save(PX + "out/sneak-v3-b2.native.png")
