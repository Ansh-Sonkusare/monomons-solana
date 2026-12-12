"""Contact sheet: sprites side by side on the app's dark background, each fit to one cell height (nearest-neighbour).

usage: uv run roster.py <out.png> <sprite.png>... [--h 315]
"""
import argparse
from pathlib import Path

from PIL import Image, ImageDraw

BG, CELL_BG = (7, 6, 5), (18, 14, 12)  # app --bg and --s1


def sheet(files, out, h=315, pad=12):
    ims = [Image.open(f).convert("RGBA") for f in files]
    fits = [im.resize((round(im.width * h / im.height), h), Image.NEAREST) if im.height != h else im for im in ims]
    W = sum(im.width + pad for im in fits) + pad
    canvas = Image.new("RGB", (W, h + 2 * pad + 16), BG)
    d = ImageDraw.Draw(canvas)
    x = pad
    for f, im in zip(files, fits):
        d.rectangle((x, pad, x + im.width - 1, pad + h - 1), CELL_BG)
        canvas.paste(im, (x, pad), im)
        d.text((x, pad + h + 3), Path(f).stem[:18], fill=(200, 180, 150))
        x += im.width + pad
    canvas.save(out)
    print(out, canvas.size)


if __name__ == "__main__":
    ap = argparse.ArgumentParser()
    ap.add_argument("out")
    ap.add_argument("files", nargs="+")
    ap.add_argument("--h", type=int, default=315)
    a = ap.parse_args()
    sheet(a.files, a.out, a.h)
