"""Brand a native-res scene as the 2880x1800 sneak-peek banner.
usage: uv run banner.py <scene.native.png> <out.png>

Text-zone darkening happens at native resolution as a palette value shift, so the scrim stays on
the pixel grid (no blurred overlays). The wordmark is pipeline-processed onto the
same 5px grid as the art. Type: Cinzel SemiBold caps, 0.16em tracking.
"""
import sys
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw

from pixel import PINKS, ROOT, load_palette, nearest, oklab, process

sys.path.insert(0, str(ROOT / "marketing/art/v2/src"))
from compose import font, text  # noqa: E402

HEAD, SUB = (0xf1, 0xd7, 0x9a), (0x9a, 0x8a, 0x70)
S, M = 5, 155  # art pixel size, margin (multiple of S)


def scrim(native):
    """Dim the logo and tagline zones like a lighting falloff: each pixel's OKLab lightness and chroma drop in
    proportion to zone strength, then snap back to the palette. No spatial dither, no blur."""
    pal = load_palette(exclude=PINKS)
    pal_lab = oklab(pal)
    rgb = np.asarray(native.convert("RGB"))
    h, w = rgb.shape[:2]
    y, x = np.mgrid[0:h, 0:w] / np.array([h, w])[:, None, None]
    smooth = lambda v: v * v * (3 - 2 * v)
    left = smooth(np.clip(1 - x / 0.5, 0, 1))
    s = np.maximum(left * smooth(np.clip(1 - y / 0.32, 0, 1)),  # logo zone
                   smooth(np.clip(1 - x / 0.6, 0, 1)) * smooth(np.clip((y - 0.6) / 0.2, 0, 1)) * 1.1)  # tagline zone
    s = np.clip(s + left * 0.2, 0, 1)[..., None]
    lab = oklab(rgb) * (1 - np.concatenate([s * 0.62, s * 0.5, s * 0.5], -1))
    return Image.fromarray(pal[nearest(lab, pal_lab)].astype(np.uint8))


def banner(native_path, out):
    native = scrim(Image.open(native_path))
    img = native.resize((native.width * S, native.height * S), Image.NEAREST).convert("RGBA")
    W, H = img.size

    wm_path = Path(out).with_name("wordmark-px.png")
    process("logo", ROOT / "app/public/brand/wordmark.png", wm_path, native=(168, 56), scale=S)
    wm = Image.open(wm_path)
    img.alpha_composite(wm, (M - 10, M - 40))

    layer = Image.new("RGBA", img.size, (0, 0, 0, 0))
    d = ImageDraw.Draw(layer)
    hs, ss = 60, 30
    hf, sf = font(hs, 600), font(ss, 600)
    hy, sy = H - 200, H - 118
    d.rectangle((M, hy - 34, M + 90, hy - 30), fill=HEAD + (220,))
    for (x0, y0), s, f, c, tr in [((M, hy), "OWN WHAT YOU SUMMON", hf, HEAD, round(hs * .16)),
                                  ((M, sy), "SEASON I · THE ASHEN CROWN · COMING TO SOLANA", sf, SUB, round(ss * .16))]:
        text(d, (x0 + 3, y0 + 4), s, f, (8, 6, 14, 255), tr)  # hard drop shadow, no blur
        text(d, (x0, y0), s, f, c + (255,), tr)
    img = Image.alpha_composite(img, layer)
    img.convert("RGB").save(out, optimize=True)
    wm_path.unlink(); wm_path.with_suffix(".native.png").unlink()
    print(out)


if __name__ == "__main__":
    banner(sys.argv[1], sys.argv[2])
