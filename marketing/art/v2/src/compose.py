"""Monomons v2 social cards: pixel-grid normalise raw art, then brand it.
usage: compose.py <name> <raw.png> [colors]
"""
import math, sys
from pathlib import Path
from PIL import Image, ImageChops, ImageDraw, ImageFilter, ImageFont

ROOT = Path("/Users/anshsonkusare/code/monomons-solana")
OUT = ROOT / "marketing/art/v2"
FONT = Path(__file__).parent / "Cinzel.ttf"
PX = 4  # one art pixel = 4 screen pixels on every card

CANDLE, GOLD, SHADOW = (244, 228, 196), (214, 168, 78), (8, 6, 14)

CARDS = {
    "key-art": ((1600, 900), "own what you summon", "live on solana devnet", 0),
    "versus": ((1600, 900), "3v3. sealed moves. no cheating.", None, 0),
    "summon": ((1200, 1200), "fate decides. the chain proves it.", None, 0),
    "ranked": ((1200, 1200), "climb the crimson ladder", None, 0),
    "teaser": ((1200, 1200), "something gothic is coming", None, 0),
    "spotlight-seravine": ((1200, 1500), "Seravine Ashcourt", "Pyromancer", 5),
    "spotlight-kael": ((1200, 1500), "Kael Duskmere", "Spellthief", 4),
}


def cover(im, w, h):
    s = max(w / im.width, h / im.height)
    im = im.resize((round(im.width * s), round(im.height * s)), Image.LANCZOS)
    l, t = (im.width - w) // 2, (im.height - h) // 2
    return im.crop((l, t, l + w, t + h))


def pixelate(raw, size, colors):
    """Snap to one uniform PX grid and a limited palette."""
    w, h = size[0] // PX, size[1] // PX
    small = cover(raw.convert("RGB"), size[0], size[1]).resize((w, h), Image.BOX)
    if colors:  # off by default: Pillow's quantizers wash out skin and accent colours
        small = small.quantize(colors, method=Image.Quantize.MEDIANCUT, dither=Image.Dither.NONE).convert("RGB")
    return small.resize(size, Image.NEAREST)


def font(px, wght=700):
    f = ImageFont.truetype(str(FONT), px)
    f.set_variation_by_axes([wght])
    return f


def text(d, xy, s, f, fill, track=0):
    """Draw tracked text with a soft shadow layer drawn by the caller."""
    x, y = xy
    for ch in s:
        d.text((x, y), ch, font=f, fill=fill)
        x += d.textlength(ch, font=f) + track
    return x


def width(d, s, f, track=0):
    return sum(d.textlength(ch, font=f) + track for ch in s) - track


def star(d, cx, cy, r, fill):
    pts = [(cx + (r if i % 2 == 0 else r * 0.42) * math.sin(i * math.pi / 5),
            cy - (r if i % 2 == 0 else r * 0.42) * math.cos(i * math.pi / 5)) for i in range(10)]
    d.polygon(pts, fill=fill)


def card(name, raw_path, colors=0):
    (W, H), head, sub, stars = CARDS[name]
    base = pixelate(Image.open(raw_path), (W, H), colors)
    (OUT / "base").mkdir(parents=True, exist_ok=True)
    base.save(OUT / "base" / f"{name}.png")

    img = base.convert("RGBA")
    # vignette + bottom text scrim + light top scrim for the wordmark
    shade = Image.new("L", (W, H), 0)
    sd = ImageDraw.Draw(shade)
    for y in range(H):
        b = max(0.0, (y / H - 0.58) / 0.42) ** 1.6 * 215
        t = max(0.0, (0.16 - y / H) / 0.16) ** 1.5 * 120
        sd.line([(0, y), (W, y)], fill=int(min(235, b + t)))
    vig = Image.new("L", (W // 8, H // 8), 0)
    vd = ImageDraw.Draw(vig)
    vd.ellipse((-W // 40, -H // 40, W // 8 + W // 40, H // 8 + H // 40), fill=255)
    vig = vig.filter(ImageFilter.GaussianBlur(W // 70)).resize((W, H), Image.BILINEAR)
    vig = vig.point(lambda v: int((255 - v) * 0.55))
    mask = ImageChops.add(shade, vig)
    img = Image.composite(Image.new("RGBA", (W, H), SHADOW + (255,)), img, mask)

    M = 64  # one margin for every card
    # wordmark, top-left, fixed width on every card
    wm = Image.open(ROOT / "app/public/brand/wordmark.png").convert("RGBA")
    ww = 340
    wm = wm.resize((ww, round(wm.height * ww / wm.width)), Image.LANCZOS)
    glow = Image.new("RGBA", img.size, (0, 0, 0, 0))
    a = wm.getchannel("A").filter(ImageFilter.GaussianBlur(10)).point(lambda v: int(v * 0.7))
    glow.paste(Image.new("RGBA", wm.size, (0, 0, 0, 255)), (M, M - 8), a)
    img = Image.alpha_composite(img, glow)
    img.alpha_composite(wm, (M, M - 8))

    # headline block, bottom-left
    layer = Image.new("RGBA", img.size, (0, 0, 0, 0))
    d = ImageDraw.Draw(layer)
    hf, sf = font(64, 700), font(28, 600)
    heads = [head]
    if width(d, head, hf, 1) > W - 2 * M:  # wrap in two, preferring a break after a period
        words = head.split()
        cuts = range(1, len(words))
        cut = min(cuts, key=lambda i: (not words[i - 1].endswith("."),
                                       abs(len(" ".join(words[:i])) - len(" ".join(words[i:])))))
        heads = [" ".join(words[:cut]), " ".join(words[cut:])]
    LH = 76  # headline line height
    hy = H - M - 64 - (52 if (sub or stars) else 0) - LH * (len(heads) - 1)
    lines = [((M, hy + LH * i), h, hf, CANDLE, 1) for i, h in enumerate(heads)]
    sy = hy + LH * (len(heads) - 1) + 88
    if sub:
        lines.append(((M, sy), sub.upper(), sf, GOLD, 5))
    # gold rule above the headline
    d.rectangle((M, hy - 26, M + 72, hy - 23), fill=GOLD + (255,))
    shadow = Image.new("RGBA", img.size, (0, 0, 0, 0))
    sdw = ImageDraw.Draw(shadow)
    for (x, y), s, f, c, tr in lines:
        text(sdw, (x + 2, y + 3), s, f, (0, 0, 0, 230), tr)
    end = None
    for (x, y), s, f, c, tr in lines:
        end = text(d, (x, y), s, f, c + (255,), tr)
    if stars:
        x0 = end + 18 if sub else M
        d.text((x0, sy), "·", font=sf, fill=GOLD + (255,))
        x0 += d.textlength("·", font=sf) + 18
        for i in range(stars):
            star(sdw, x0 + 14 + i * 34 + 2, sy + 19, 13, (0, 0, 0, 230))
            star(d, x0 + 14 + i * 34, sy + 16, 13, GOLD + (255,))
    shadow = shadow.filter(ImageFilter.GaussianBlur(4))
    img = Image.alpha_composite(img, shadow)
    img = Image.alpha_composite(img, layer)
    img.convert("RGB").save(OUT / f"{name}-card.png", optimize=True)
    print(OUT / f"{name}-card.png")


if __name__ == "__main__":
    card(sys.argv[1], sys.argv[2], int(sys.argv[3]) if len(sys.argv) > 3 else 0)
