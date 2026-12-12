"""Monomons sneak-peek banner (2880x1800): v2 pixel pipeline, wordmark top-left, small tagline bottom-left.
usage: sneak.py <raw.png> <out.png>
"""
import sys
from PIL import Image, ImageDraw, ImageFilter
from compose import ROOT, SHADOW, pixelate, font, text

HEAD, SUB = (0xf1, 0xd7, 0x9a), (0x9a, 0x8a, 0x70)

W, H, M = 2880, 1800, 152  # generous margin


def banner(raw_path, out):
    img = pixelate(Image.open(raw_path), (W, H), 0).convert("RGBA")
    # left-side and bottom-left darkening so type sits on calm shadow
    mask = Image.new("L", (W // 8, H // 8), 0)
    md = ImageDraw.Draw(mask)
    for x in range(W // 8):
        for y in range(0, H // 8):
            l = max(0.0, 1 - x / (W / 8 * 0.5)) ** 1.5 * 150
            b = max(0.0, (y / (H / 8) - 0.7) / 0.3) ** 1.5 * 170
            t = max(0.0, 1 - y / (H / 8 * 0.22)) ** 1.5 * 90
            md.point((x, y), int(min(220, l + b + t)))
    mask = mask.filter(ImageFilter.GaussianBlur(6)).resize((W, H), Image.BILINEAR)
    img = Image.composite(Image.new("RGBA", (W, H), SHADOW + (255,)), img, mask)

    wm = Image.open(ROOT / "app/public/brand/wordmark.png").convert("RGBA")
    ww = 720
    wm = wm.resize((ww, round(wm.height * ww / wm.width)), Image.LANCZOS)
    glow = Image.new("RGBA", img.size, (0, 0, 0, 0))
    a = wm.getchannel("A").filter(ImageFilter.GaussianBlur(18)).point(lambda v: int(v * 0.7))
    glow.paste(Image.new("RGBA", wm.size, (0, 0, 0, 255)), (M, M - 24), a)
    img = Image.alpha_composite(img, glow)
    img.alpha_composite(wm, (M, M - 24))

    # app navbar style: Cinzel SemiBold, caps, 0.16em tracking
    layer, shadow, glow = (Image.new("RGBA", img.size, (0, 0, 0, 0)) for _ in range(3))
    d, sd, gd = ImageDraw.Draw(layer), ImageDraw.Draw(shadow), ImageDraw.Draw(glow)
    hs, ss = 72, 32
    hf, sf = font(hs, 600), font(ss, 600)
    hy, sy = H - M - 140, H - M - 40
    d.rectangle((M, hy - 44, M + 112, hy - 40), fill=HEAD + (200,))
    for (x, y), s, f, c, tr in [((M, hy), "OWN WHAT YOU SUMMON", hf, HEAD, round(hs * .16)),
                                ((M, sy), "SEASON I · THE ASHEN CROWN · COMING TO SOLANA", sf, SUB, round(ss * .16))]:
        text(sd, (x + 3, y + 4), s, f, (0, 0, 0, 230), tr)
        if c == HEAD:
            text(gd, (x, y), s, f, HEAD + (110,), tr)
        text(d, (x, y), s, f, c + (255,), tr)
    img = Image.alpha_composite(img, shadow.filter(ImageFilter.GaussianBlur(6)))
    img = Image.alpha_composite(img, glow.filter(ImageFilter.GaussianBlur(14)))
    img = Image.alpha_composite(img, layer)
    img.convert("RGB").save(out, optimize=True)
    print(out)


if __name__ == "__main__":
    banner(sys.argv[1], sys.argv[2])
